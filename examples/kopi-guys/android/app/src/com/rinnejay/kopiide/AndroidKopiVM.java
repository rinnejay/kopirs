package com.rinnejay.kopiide;

import android.app.Activity;
import android.content.Context;
import android.content.res.AssetManager;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import android.util.Log;
import android.view.Surface;

import java.io.IOException;
import java.io.InputStream;
import java.net.InetSocketAddress;
import java.net.Socket;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicInteger;

/**
 * AndroidKopiVM — Wrapper Java untuk Kopi VM native library (libkopivm.so).
 *
 * Menyediakan:
 * - Lifecycle management (init, load, run, shutdown)
 * - JNI callbacks (stdout, stderr, error, exit)
 * - Input injection (touch, key, gamepad)
 * - Asset access (AAssetManager bridge)
 *
 * GPU (Vulkan/OpenGL ES), audio (OpenSL ES/OpenAL), waktu, dan socket
 * dijalankan langsung oleh VM native lewat dlopen — bukan callback Java.
 * Interface NetworkCallback/AudioCallback/VulkanCallback dipertahankan
 * hanya untuk kompatibilitas API lama dan tidak lagi dipanggil VM.
 *
 * Dipakai oleh MainActivity untuk menjalankan game Kopi di Android.
 */
public final class AndroidKopiVM {
    static {
        System.loadLibrary("kopivm");
    }

    // =====================================================================
    // Native methods (implemented in kopivm_android.c)
    // =====================================================================
    private static native void nativeInit(AssetManager assetManager, Class<?> callbacks);
    private static native boolean nativeLoad(byte[] kbcBytecode);
    private static native int nativeRun();
    private static native void nativeRunAsync();
    private static native void nativeShutdown();
    private static native void nativeSetSurface(Surface surface);
    private static native void nativeSetCacheDir(String path);
    private static native void nativeSetHeapSize(int sizeBytes);
    private static native long nativeGetMemoryUsage();
    private static native int nativeGetThreadCount();
    private static native void nativeInjectTouch(int action, int pointerId, float x, float y, long timestamp);
    private static native void nativeInjectKey(int keyCode, int action, int metaState);
    private static native void nativeInjectGamepad(int deviceId, int button, float value);

    // =====================================================================
    // Callbacks dari C → Java (dipanggil via JNI dari kopivm_jni.c)
    // =====================================================================

    /** Callback stdout: System.out.println di Kopi → Log.d */
    public static void jniStdout(String text) {
        if (sStdoutCallback != null) {
            sStdoutCallback.onPrint(text);
        } else {
            Log.d("KOPI_STDOUT", text);
        }
    }

    /** Callback stderr: System.err.println di Kopi → Log.e */
    public static void jniStderr(String text) {
        if (sStderrCallback != null) {
            sStderrCallback.onPrint(text);
        } else {
            Log.e("KOPI_STDERR", text);
        }
    }

    /** Callback error runtime: VM error → Log.e + callback */
    public static void jniOnError(int code, String message) {
        Log.e("KOPI_VM_ERROR", "code=" + code + " msg=" + message);
        if (sErrorCallback != null) {
            sErrorCallback.onError(code, message);
        }
    }

    /** Callback exit: VM selesai (halt/error) → callback */
    public static void jniOnExit(int exitCode) {
        Log.d("KOPI_VM_EXIT", "exitCode=" + exitCode);
        if (sExitCallback != null) {
            sExitCallback.onExit(exitCode);
        }
    }

    // =====================================================================
    // Callback interfaces
    // =====================================================================

    public interface StdoutCallback { void onPrint(String text); }
    public interface StderrCallback { void onPrint(String text); }
    public interface ErrorCallback { void onError(int code, String message); }
    public interface ExitCallback { void onExit(int exitCode); }

    public interface NetworkCallback {
        int socketOpen(String host, int port);
        int socketRead(int fd, byte[] buf, int len);
        int socketWrite(int fd, byte[] buf, int len);
        void socketClose(int fd);
    }

    public interface VulkanCallback {
        int vkInit(Object surface);
        int vkCreatePipeline(String vertSpirv, String fragSpirv, int layout);
        void vkDrawIndexed(int pipeline, int vb, int ib, int count,
                           int instances, int firstIndex, int vertexOffset, int firstInstance);
        int vkCreateBuffer(int usage, int size, byte[] data);
        void vkUpdateBuffer(int buffer, int offset, byte[] data);
        int vkCreateTexture(int width, int height, int format, byte[] data);
        void vkSetViewport(int x, int y, int w, int h);
        void vkPresent();
    }

    public interface AudioCallback {
        int audioCreateBuffer(int channels, int sampleRate, byte[] pcm);
        int audioPlay(int bufferId, float volume, float pitch, boolean loop);
        void audioStop(int sourceId);
        void audioSetListener(float x, float y, float z, float fx, float fy, float fz);
        void audioSetSourcePos(int sourceId, float x, float y, float z);
    }

    // =====================================================================
    // Static callback holders
    // =====================================================================
    private static StdoutCallback sStdoutCallback;
    private static StderrCallback sStderrCallback;
    private static ErrorCallback sErrorCallback;
    private static ExitCallback sExitCallback;
    private static NetworkCallback sNetworkCallback;
    private static VulkanCallback sVulkanCallback;
    private static AudioCallback sAudioCallback;

    // =====================================================================
    // Network callback implementation (default: Java Socket)
    // =====================================================================
    private static final class DefaultNetworkCallback implements NetworkCallback {
        private final ConcurrentHashMap<Integer, Socket> sockets = new ConcurrentHashMap<>();
        private final AtomicInteger fdCounter = new AtomicInteger(1);

        @Override
        public int socketOpen(String host, int port) {
            try {
                Socket socket = new Socket();
                socket.connect(new InetSocketAddress(host, port), 5000);
                socket.setSoTimeout(0); // blocking
                int fd = fdCounter.getAndIncrement();
                sockets.put(fd, socket);
                return fd;
            } catch (IOException e) {
                Log.e("KOPI_NET", "socketOpen failed: " + e.getMessage());
                return -1;
            }
        }

        @Override
        public int socketRead(int fd, byte[] buf, int len) {
            Socket socket = sockets.get(fd);
            if (socket == null) return -1;
            try {
                return socket.getInputStream().read(buf, 0, len);
            } catch (IOException e) {
                return -1;
            }
        }

        @Override
        public int socketWrite(int fd, byte[] buf, int len) {
            Socket socket = sockets.get(fd);
            if (socket == null) return -1;
            try {
                socket.getOutputStream().write(buf, 0, len);
                return len;
            } catch (IOException e) {
                return -1;
            }
        }

        @Override
        public void socketClose(int fd) {
            Socket socket = sockets.remove(fd);
            if (socket != null) {
                try { socket.close(); } catch (IOException ignored) {}
            }
        }
    }

    // =====================================================================
    // Audio callback implementation (default: AudioTrack - stub)
    // =====================================================================
    private static final class DefaultAudioCallback implements AudioCallback {
        @Override public int audioCreateBuffer(int channels, int sampleRate, byte[] pcm) { return 1; }
        @Override public int audioPlay(int bufferId, float volume, float pitch, boolean loop) { return 1; }
        @Override public void audioStop(int sourceId) {}
        @Override public void audioSetListener(float x, float y, float z, float fx, float fy, float fz) {}
        @Override public void audioSetSourcePos(int sourceId, float x, float y, float z) {}
    }

    // =====================================================================
    // Vulkan callback implementation (stub - butuh implementasi Vulkan penuh)
    // =====================================================================
    private static final class DefaultVulkanCallback implements VulkanCallback {
        @Override public int vkInit(Object surface) { return 1; }
        @Override public int vkCreatePipeline(String vert, String frag, int layout) { return 1; }
        @Override public void vkDrawIndexed(int p, int vb, int ib, int c, int inst, int fi, int vo, int fii) {}
        @Override public int vkCreateBuffer(int u, int s, byte[] d) { return 1; }
        @Override public void vkUpdateBuffer(int b, int o, byte[] d) {}
        @Override public int vkCreateTexture(int w, int h, int f, byte[] d) { return 1; }
        @Override public void vkSetViewport(int x, int y, int w, int h) {}
        @Override public void vkPresent() {}
    }

    // =====================================================================
    // Lifecycle
    // =====================================================================

    /**
     * Inisialisasi VM. Harus dipanggil sebelum load/run.
     *
     * @param context Context aplikasi (untuk AssetManager)
     * @param stdoutCb Callback untuk System.out.println
     * @param stderrCb Callback untuk System.err.println
     * @param errorCb Callback untuk VM runtime error
     * @param exitCb Callback untuk VM exit (halt/error)
     * @param networkCb Diabaikan (socket kini native di VM)
     * @param audioCb Diabaikan (audio kini native di VM)
     * @param vulkanCb Diabaikan (Vulkan/GLES kini native di VM)
     */
    public static void init(Context context,
                            StdoutCallback stdoutCb,
                            StderrCallback stderrCb,
                            ErrorCallback errorCb,
                            ExitCallback exitCb,
                            NetworkCallback networkCb,
                            AudioCallback audioCb,
                            VulkanCallback vulkanCb) {
        sStdoutCallback = stdoutCb;
        sStderrCallback = stderrCb;
        sErrorCallback = errorCb;
        sExitCallback = exitCb;
        sNetworkCallback = networkCb != null ? networkCb : new DefaultNetworkCallback();
        sAudioCallback = audioCb != null ? audioCb : new DefaultAudioCallback();
        sVulkanCallback = vulkanCb != null ? vulkanCb : new DefaultVulkanCallback();

        nativeInit(context.getAssets(), AndroidKopiVM.class);
    }

    /**
     * Load bytecode .kbc dari byte array.
     * @return true jika berhasil
     */
    public static boolean load(byte[] kbcBytecode) {
        if (kbcBytecode == null || kbcBytecode.length == 0) return false;
        return nativeLoad(kbcBytecode);
    }

    /**
     * Load bytecode dari asset file.
     * @param assetPath Path relatif di assets/ (mis. "game.kbc")
     * @return true jika berhasil
     */
    public static boolean loadFromAsset(Context context, String assetPath) {
        byte[] data;
        try (InputStream is = context.getAssets().open(assetPath)) {
            int n = is.available();
            if (n <= 0) n = 1 << 20;
            data = new byte[n];
            int off = 0;
            while (off < n) {
                int r = is.read(data, off, n - off);
                if (r <= 0) break;
                off += r;
            }
            if (off != n) {
                byte[] trimmed = new byte[off];
                System.arraycopy(data, 0, trimmed, 0, off);
                data = trimmed;
            }
        } catch (IOException e) {
            Log.e("KOPI_VM", "loadFromAsset failed: " + e.getMessage());
            return false;
        }
        return load(data);
    }

    /**
     * Jalankan VM (blocking hingga halt/error).
     * @return exit code (0 = sukses, non-zero = error)
     */
    public static int run() {
        return nativeRun();
    }

    /**
     * Jalankan VM async (non-blocking). Exit callback dipanggil saat selesai.
     */
    public static void runAsync() {
        nativeRunAsync();
    }

    /**
     * Shutdown VM, bebaskan resource native.
     */
    public static void shutdown() {
        nativeShutdown();
    }

    /**
     * Serahkan Surface (dari SurfaceHolder/SurfaceView) agar glInit/vkInit
     * memakai jendela onscreen. Panggil sebelum run(), dari thread UI.
     */
    public static void setSurface(Surface s) {
        nativeSetSurface(s);
    }

    // =====================================================================
    // Pengaturan jendela dari program Kopi (Net.platform)
    // =====================================================================

    private static volatile java.lang.ref.WeakReference<Activity> sActivity;

    /**
     * Daftarkan Activity host agar VM native bisa menjalankan pengaturan
     * jendela yang diminta program Kopi lewat {@code Net.platform()}.
     */
    public static void attachActivity(Activity activity) {
        sActivity = activity == null
                ? null
                : new java.lang.ref.WeakReference<Activity>(activity);
    }

    /**
     * Jembatan VM native → host. Dipanggil dari thread render Kopi
     * (kopivm_host_platform); pekerjaan WindowManager dijadwalkan ke
     * UI thread agar aman.
     *
     * @return ≥0 bila permintaan diterima, &lt;0 bila tidak didukung
     */
    public static int platform(final int op, final int a, final int b) {
        final Activity act = sActivity == null ? null : sActivity.get();
        if (act == null) return -1;
        if (op == KopiPlatform.CAPS) return 1;
        Handler h = new Handler(Looper.getMainLooper());
        h.post(new Runnable() {
            @Override public void run() {
                KopiPlatform.apply(act, op, a, b);
            }
        });
        return 0;
    }

    // =====================================================================
    // Configuration
    // =====================================================================

    /**
     * Direktori cache program biner shader (biasanya Context.getCacheDir).
     * Peluncuran berikutnya memuat executable GPU dari sini, jadi GLSL
     * tidak perlu dikompilasi ulang. Panggil sebelum run().
     */
    public static void setCacheDir(String path) {
        nativeSetCacheDir(path);
    }

    /** Set heap size VM (dalam bytes) sebelum init. Default 8MB. */
    public static void setHeapSize(int sizeBytes) {
        nativeSetHeapSize(sizeBytes);
    }

    /** Get current heap usage (bytes). */
    public static long getMemoryUsage() {
        return nativeGetMemoryUsage();
    }

    /** Get thread count VM. */
    public static int getThreadCount() {
        return nativeGetThreadCount();
    }

    // =====================================================================
    // Input injection (dipanggil dari MainActivity onTouchEvent, dll)
    // =====================================================================

    /** Inject touch event. Action: 0=down, 1=move, 2=up, 3=cancel (sama dgn Touch.kop). */
    public static void injectTouch(int action, int pointerId, float x, float y, long timestamp) {
        nativeInjectTouch(action, pointerId, x, y, timestamp);
    }

    /** Inject key event. Action: 0=DOWN, 1=UP. */
    public static void injectKey(int keyCode, int action, int metaState) {
        nativeInjectKey(keyCode, action, metaState);
    }

    /** Inject gamepad event. Value: 0.0=released, 1.0=pressed, analog 0..1. */
    public static void injectGamepad(int deviceId, int button, float value) {
        nativeInjectGamepad(deviceId, button, value);
    }

    // =====================================================================
    // Network callback access (untuk JNI bridge)
    // =====================================================================

    public static int jniSocketOpen(String host, int port) {
        return sNetworkCallback != null ? sNetworkCallback.socketOpen(host, port) : -1;
    }

    public static int jniSocketRead(int fd, byte[] buf, int len) {
        return sNetworkCallback != null ? sNetworkCallback.socketRead(fd, buf, len) : -1;
    }

    public static int jniSocketWrite(int fd, byte[] buf, int len) {
        return sNetworkCallback != null ? sNetworkCallback.socketWrite(fd, buf, len) : -1;
    }

    public static void jniSocketClose(int fd) {
        if (sNetworkCallback != null) sNetworkCallback.socketClose(fd);
    }

    // =====================================================================
    // Audio callback access
    // =====================================================================

    public static int jniAudioCreateBuffer(int channels, int sampleRate, byte[] pcm) {
        return sAudioCallback != null ? sAudioCallback.audioCreateBuffer(channels, sampleRate, pcm) : 0;
    }

    public static int jniAudioPlay(int bufferId, float volume, float pitch, boolean loop) {
        return sAudioCallback != null ? sAudioCallback.audioPlay(bufferId, volume, pitch, loop) : 0;
    }

    public static void jniAudioStop(int sourceId) {
        if (sAudioCallback != null) sAudioCallback.audioStop(sourceId);
    }

    public static void jniAudioSetListener(float x, float y, float z, float fx, float fy, float fz) {
        if (sAudioCallback != null) sAudioCallback.audioSetListener(x, y, z, fx, fy, fz);
    }

    public static void jniAudioSetSourcePos(int sourceId, float x, float y, float z) {
        if (sAudioCallback != null) sAudioCallback.audioSetSourcePos(sourceId, x, y, z);
    }

    // =====================================================================
    // Vulkan callback access
    // =====================================================================

    public static int jniVkInit(Object surface) {
        return sVulkanCallback != null ? sVulkanCallback.vkInit(surface) : 0;
    }

    public static int jniVkCreatePipeline(String vert, String frag, int layout) {
        return sVulkanCallback != null ? sVulkanCallback.vkCreatePipeline(vert, frag, layout) : 0;
    }

    public static void jniVkDrawIndexed(int pipeline, int vb, int ib, int count,
                                        int instances, int firstIndex, int vertexOffset, int firstInstance) {
        if (sVulkanCallback != null) {
            sVulkanCallback.vkDrawIndexed(pipeline, vb, ib, count,
                                          instances, firstIndex, vertexOffset, firstInstance);
        }
    }

    public static int jniVkCreateBuffer(int usage, int size, byte[] data) {
        return sVulkanCallback != null ? sVulkanCallback.vkCreateBuffer(usage, size, data) : 0;
    }

    public static void jniVkUpdateBuffer(int buffer, int offset, byte[] data) {
        if (sVulkanCallback != null) sVulkanCallback.vkUpdateBuffer(buffer, offset, data);
    }

    public static int jniVkCreateTexture(int width, int height, int format, byte[] data) {
        return sVulkanCallback != null ? sVulkanCallback.vkCreateTexture(width, height, format, data) : 0;
    }

    public static void jniVkSetViewport(int x, int y, int w, int h) {
        if (sVulkanCallback != null) sVulkanCallback.vkSetViewport(x, y, w, h);
    }

    public static void jniVkPresent() {
        if (sVulkanCallback != null) sVulkanCallback.vkPresent();
    }

    // =====================================================================
    // Time helpers (dipakai Net.time, Net.mono, Net.sleep di Kopi)
    // =====================================================================

    public static long jniTime() {
        return System.currentTimeMillis() / 1000;
    }

    public static long jniMono() {
        return SystemClock.uptimeMillis();
    }

    public static void jniSleep(long ms) {
        try { Thread.sleep(ms); } catch (InterruptedException e) { Thread.currentThread().interrupt(); }
    }
}