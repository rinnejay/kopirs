package com.rinnejay.kopiguys;

import android.app.Activity;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.util.Log;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.view.SurfaceView;

import com.rinnejay.kopiide.AndroidKopiVM;

/**
 * MainActivity — host tipis untuk penampil 3D Kopi.
 *
 * Java hanya menyediakan SurfaceView, siklus hidup, dan meneruskan
 * sentuhan/tombol ke antrean input VM.
 *
 * Semua pengaturan jendela (fullscreen/immersive, cutout poni, orientasi,
 * refresh rate, layar tetap menyala) ditentukan oleh program Kopi lewat
 * builtin Net.platform() dan dieksekusi di VM native — bukan di-hardcode
 * di sini.
 */
public class MainActivity extends Activity
        implements SurfaceHolder.Callback {

    private static final String TAG = "KopiGuys";

    private SurfaceView surfaceView;
    private volatile boolean vmInited = false;
    private volatile boolean vmStarted = false;
    private volatile boolean vmExited = false;
    private volatile boolean preloadDone = false;
    private volatile boolean preloadOk = false;
    private Thread preloadThread;
    private final Handler ui = new Handler(Looper.getMainLooper());

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);

        installCrashLog();
        AndroidKopiVM.attachActivity(this);

        surfaceView = new SurfaceView(this);
        surfaceView.getHolder().addCallback(this);
        surfaceView.setFocusable(true);
        surfaceView.setFocusableInTouchMode(true);
        setContentView(surfaceView);

        // Baca + parse kopi_guys.kbc di thread latar selagi Surface disiapkan.
        // Ini memindahkan ~ratusan ms kerja dari jalur first-frame.
        preloadVm();
    }

    /**
     * Tulis stack trace ke berkas agar crash di perangkat bisa diperiksa
     * tanpa adb: Android/data/com.rinnejay.kopiguys/files/crash.txt
     */
    private void installCrashLog() {
        final Thread.UncaughtExceptionHandler prev =
                Thread.getDefaultUncaughtExceptionHandler();
        Thread.setDefaultUncaughtExceptionHandler(
                new Thread.UncaughtExceptionHandler() {
            @Override public void uncaughtException(Thread t, Throwable e) {
                Log.e(TAG, "crash di " + t.getName(), e);
                try {
                    java.io.File dir = getExternalFilesDir(null);
                    if (dir != null) {
                        java.io.FileWriter fw = new java.io.FileWriter(
                                new java.io.File(dir, "crash.txt"), false);
                        fw.write("thread: " + t.getName() + "\n");
                        fw.write(Log.getStackTraceString(e));
                        fw.close();
                    }
                } catch (Throwable ignored) {
                    // jangan menutupi crash asli
                }
                if (prev != null) prev.uncaughtException(t, e);
            }
        });
    }

    private void preloadVm() {
        preloadThread = new Thread(new Runnable() {
            @Override public void run() {
                try {
                    initVm();
                    preloadOk = AndroidKopiVM.loadFromAsset(
                            MainActivity.this, "kopi_guys.kbc");
                    if (!preloadOk) Log.e(TAG, "gagal memuat kopi_guys.kbc");
                } catch (Throwable t) {
                    Log.e(TAG, "preload gagal: " + t);
                    preloadOk = false;
                } finally {
                    preloadDone = true;
                }
            }
        }, "kopi-preload");
        preloadThread.setDaemon(true);
        preloadThread.start();
    }

    private void initVm() {
        AndroidKopiVM.init(getApplicationContext(),
                new AndroidKopiVM.StdoutCallback() {
                    @Override public void onPrint(String text) { Log.d(TAG, text); }
                },
                new AndroidKopiVM.StderrCallback() {
                    @Override public void onPrint(String text) { Log.e(TAG, text); }
                },
                new AndroidKopiVM.ErrorCallback() {
                    @Override public void onError(int code, String message) {
                        Log.e(TAG, "vm error " + code + ": " + message);
                    }
                },
                new AndroidKopiVM.ExitCallback() {
                    @Override public void onExit(int code) {
                        Log.d(TAG, "vm exit " + code);
                        vmExited = true;
                        ui.post(new Runnable() {
                            @Override public void run() { finish(); }
                        });
                    }
                },
                null, null, null);

        // Cache program biner shader: setelah peluncuran pertama, GLSL
        // tidak dikompilasi ulang (driver memuat executable GPU langsung).
        AndroidKopiVM.setCacheDir(getCacheDir().getAbsolutePath());
    }

    private void startVmOnce() {
        if (vmStarted) return;
        vmStarted = true;

        // Tunggu preload (biasanya sudah selesai saat Surface siap).
        if (preloadThread != null && !preloadDone) {
            try {
                preloadThread.join();
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
            }
        }
        if (!preloadDone) {
            // preload tidak berjalan (mis. exception) → jalur sinkron
            initVm();
            preloadOk = AndroidKopiVM.loadFromAsset(this, "kopi_guys.kbc");
        }
        if (!preloadOk) {
            Log.e(TAG, "gagal memuat kopi_guys.kbc");
            vmExited = true;
            finish();
            return;
        }
        vmInited = true;
        AndroidKopiVM.runAsync();
    }

    // ── SurfaceHolder.Callback ──────────────────────────────────

    @Override
    public void surfaceCreated(SurfaceHolder holder) {
        AndroidKopiVM.setSurface(holder.getSurface());
    }

    @Override
    public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
        Surface s = holder.getSurface();
        AndroidKopiVM.setSurface(s);
        startVmOnce();
        surfaceView.requestFocus();
    }

    @Override
    public void surfaceDestroyed(SurfaceHolder holder) {
        AndroidKopiVM.setSurface(null);
    }

    // ── siklus hidup ────────────────────────────────────────────

    @Override
    protected void onResume() {
        super.onResume();
        if (surfaceView != null) {
            Surface s = surfaceView.getHolder().getSurface();
            if (s != null && s.isValid()) AndroidKopiVM.setSurface(s);
        }
    }

    @Override
    protected void onPause() {
        AndroidKopiVM.setSurface(null);
        super.onPause();
    }

    @Override
    protected void onDestroy() {
        AndroidKopiVM.attachActivity(null);
        AndroidKopiVM.setSurface(null);
        if (vmExited) {
            AndroidKopiVM.shutdown();
        } else {
            // VM masih berputar; hentikan proses agar instance native bersih
            // (VM Kopi tidak bisa dimuat ulang dalam proses yang sama).
            android.os.Process.killProcess(android.os.Process.myPid());
        }
        super.onDestroy();
    }

    @Override
    public void onBackPressed() {
        // minta loop Kopi berhenti (keycode BACK = 4)
        AndroidKopiVM.injectKey(4, 0, 0);
        ui.postDelayed(new Runnable() {
            @Override public void run() { finish(); }
        }, 800);
    }

    // ── input ───────────────────────────────────────────────────

    @Override
    public boolean dispatchTouchEvent(MotionEvent e) {
        // SurfaceView tidak clickable; teruskan semua sentuhan ke VM.
        onTouchEvent(e);
        return true;
    }

    @Override
    public boolean onTouchEvent(MotionEvent e) {
        int action = e.getActionMasked();
        switch (action) {
            case MotionEvent.ACTION_DOWN:
            case MotionEvent.ACTION_POINTER_DOWN: {
                int i = e.getActionIndex();
                AndroidKopiVM.injectTouch(0, e.getPointerId(i),
                        e.getX(i), e.getY(i), e.getEventTime());
                return true;
            }
            case MotionEvent.ACTION_MOVE: {
                int n = e.getPointerCount();
                for (int i = 0; i < n; i++) {
                    AndroidKopiVM.injectTouch(1, e.getPointerId(i),
                            e.getX(i), e.getY(i), e.getEventTime());
                }
                return true;
            }
            case MotionEvent.ACTION_UP:
            case MotionEvent.ACTION_POINTER_UP: {
                int i = e.getActionIndex();
                AndroidKopiVM.injectTouch(2, e.getPointerId(i),
                        e.getX(i), e.getY(i), e.getEventTime());
                return true;
            }
            case MotionEvent.ACTION_CANCEL: {
                int n = e.getPointerCount();
                for (int i = 0; i < n; i++) {
                    AndroidKopiVM.injectTouch(3, e.getPointerId(i),
                            e.getX(i), e.getY(i), e.getEventTime());
                }
                return true;
            }
            default:
                return true;
        }
    }

    /** Terjemahkan keycode Android ke kode PC/ASCII yang dicek game Kopi. */
    private static int gameKey(int kc) {
        if (kc >= KeyEvent.KEYCODE_A && kc <= KeyEvent.KEYCODE_Z) {
            return 65 + (kc - KeyEvent.KEYCODE_A);
        }
        if (kc >= KeyEvent.KEYCODE_0 && kc <= KeyEvent.KEYCODE_9) {
            return 48 + (kc - KeyEvent.KEYCODE_0);
        }
        switch (kc) {
            case KeyEvent.KEYCODE_SPACE:      return 32;
            case KeyEvent.KEYCODE_SHIFT_LEFT:
            case KeyEvent.KEYCODE_SHIFT_RIGHT:return 16;
            case KeyEvent.KEYCODE_ENTER:      return 13;
            case KeyEvent.KEYCODE_DPAD_UP:    return 38;
            case KeyEvent.KEYCODE_DPAD_DOWN:  return 40;
            case KeyEvent.KEYCODE_DPAD_LEFT:  return 37;
            case KeyEvent.KEYCODE_DPAD_RIGHT: return 39;
            default:                          return -1;
        }
    }

    @Override
    public boolean onKeyDown(int keyCode, KeyEvent event) {
        if (keyCode == KeyEvent.KEYCODE_BACK) {
            onBackPressed();
            return true;
        }
        int gk = gameKey(keyCode);
        if (gk >= 0) {
            AndroidKopiVM.injectKey(gk, 0, 0);
            return true;
        }
        return super.onKeyDown(keyCode, event);
    }

    @Override
    public boolean onKeyUp(int keyCode, KeyEvent event) {
        int gk = gameKey(keyCode);
        if (gk >= 0) {
            AndroidKopiVM.injectKey(gk, 1, 0);
            return true;
        }
        return super.onKeyUp(keyCode, event);
    }
}
