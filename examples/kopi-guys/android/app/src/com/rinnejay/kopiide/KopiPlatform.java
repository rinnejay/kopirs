package com.rinnejay.kopiide;

import android.app.Activity;
import android.content.pm.ActivityInfo;
import android.os.Build;
import android.util.Log;
import android.view.Display;
import android.view.View;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;

/**
 * KopiPlatform — eksekutor pengaturan jendela di sisi Android.
 *
 * Tidak dipanggil langsung oleh aplikasi. VM native memanggil
 * AndroidKopiVM.platform() ketika program Kopi memakai builtin
 * {@code Net.platform(op, a, b)}. Dengan begitu kebijakan (fullscreen,
 * orientasi, refresh) tetap ditentukan program Kopi; kelas ini hanya
 * menerjemahkannya ke WindowManager.
 */
public final class KopiPlatform {

    private static final String TAG = "KopiPlatform";

    /** Operasi Net.platform(). */
    public static final int CAPS        = 0; // → bitmask dukungan host
    public static final int FULLSCREEN  = 1; // a: 0/1
    public static final int REFRESH     = 2; // a: Hz (0 = tertinggi)
    public static final int ORIENTATION = 3; // a: lihat kode di bawah
    public static final int KEEP_ON     = 4; // a: 0/1

    private KopiPlatform() {}

    static int apply(Activity act, int op, int a, int b) {
        try {
            switch (op) {
                case FULLSCREEN:  return fullscreen(act, a != 0);
                case REFRESH:     return refresh(act, a);
                case ORIENTATION: return orientation(act, a);
                case KEEP_ON:     return keepOn(act, a != 0);
                default:          return -1;
            }
        } catch (Throwable t) {
            Log.w(TAG, "Net.platform(" + op + ") gagal", t);
            return -1;
        }
    }

    @SuppressWarnings("deprecation")
    private static int fullscreen(Activity act, boolean on) {
        Window w = act.getWindow();
        View d = w.getDecorView();
        if (!on) {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                w.setDecorFitsSystemWindows(true);
                WindowInsetsController ic = w.getInsetsController();
                if (ic != null) ic.show(WindowInsets.Type.systemBars());
            }
            w.clearFlags(WindowManager.LayoutParams.FLAG_FULLSCREEN);
            d.setSystemUiVisibility(View.SYSTEM_UI_FLAG_VISIBLE);
            return 0;
        }

        w.addFlags(WindowManager.LayoutParams.FLAG_FULLSCREEN);
        w.clearFlags(WindowManager.LayoutParams.FLAG_FORCE_NOT_FULLSCREEN);

        // Gambar sampai tepi fisik, termasuk area poni kamera. Tanpa ini
        // Android me-letterbox aplikasi landscape → balok hitam.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
            WindowManager.LayoutParams lp = w.getAttributes();
            lp.layoutInDisplayCutoutMode =
                    WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
            w.setAttributes(lp);
        }

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            w.setDecorFitsSystemWindows(false);
            WindowInsetsController ic = w.getInsetsController();
            if (ic != null) {
                ic.hide(WindowInsets.Type.systemBars());
                ic.setSystemBarsBehavior(
                        WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
            }
        }

        d.setSystemUiVisibility(
                View.SYSTEM_UI_FLAG_LAYOUT_STABLE
                        | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION
                        | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN
                        | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION
                        | View.SYSTEM_UI_FLAG_FULLSCREEN
                        | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY);
        return 0;
    }

    /**
     * Pilih mode display dengan resolusi fisik sama dan refresh tertinggi
     * (atau yang paling dekat di bawah {@code wantHz}). Bila 0, pakai
     * mode tercepat yang tersedia.
     */
    @SuppressWarnings("deprecation")
    private static int refresh(Activity act, int wantHz) {
        Window w = act.getWindow();
        Display display = act.getWindowManager().getDefaultDisplay();
        Display.Mode current = display.getMode();
        if (current == null) return -1;

        Display.Mode best = current;
        Display.Mode[] modes = display.getSupportedModes();
        if (modes != null) {
            float limit = wantHz > 0 ? (float) wantHz : 10000.0f;
            for (int i = 0; i < modes.length; i++) {
                Display.Mode m = modes[i];
                if (m.getPhysicalWidth() != current.getPhysicalWidth()
                        || m.getPhysicalHeight() != current.getPhysicalHeight())
                    continue;
                float hz = m.getRefreshRate();
                if (hz > limit + 0.5f) continue;
                if (hz > best.getRefreshRate() + 0.01f) best = m;
            }
            if (best == current && wantHz > 0) {
                // tidak ada mode ≤ permintaan → pakai yang tertinggi
                for (int i = 0; i < modes.length; i++) {
                    Display.Mode m = modes[i];
                    if (m.getPhysicalWidth() == current.getPhysicalWidth()
                            && m.getPhysicalHeight() == current.getPhysicalHeight()
                            && m.getRefreshRate() > best.getRefreshRate() + 0.01f)
                        best = m;
                }
            }
        }

        WindowManager.LayoutParams lp = w.getAttributes();
        lp.preferredDisplayModeId = best.getModeId();
        lp.preferredRefreshRate = best.getRefreshRate();
        w.setAttributes(lp);
        Log.i(TAG, "refresh " + best.getRefreshRate() + " Hz (mode "
                + best.getModeId() + ")");
        return 0;
    }

    private static int orientation(Activity act, int mode) {
        int o;
        switch (mode) {
            case 1:  o = ActivityInfo.SCREEN_ORIENTATION_LANDSCAPE; break;
            case 2:  o = ActivityInfo.SCREEN_ORIENTATION_PORTRAIT; break;
            case 3:  o = ActivityInfo.SCREEN_ORIENTATION_REVERSE_LANDSCAPE; break;
            case 4:  o = ActivityInfo.SCREEN_ORIENTATION_REVERSE_PORTRAIT; break;
            case 5:  o = ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE; break;
            case 6:  o = ActivityInfo.SCREEN_ORIENTATION_SENSOR_PORTRAIT; break;
            case 7:  o = ActivityInfo.SCREEN_ORIENTATION_FULL_SENSOR; break;
            default: o = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED; break;
        }
        act.setRequestedOrientation(o);
        return 0;
    }

    private static int keepOn(Activity act, boolean on) {
        Window w = act.getWindow();
        if (on) w.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        else    w.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        return 0;
    }
}
