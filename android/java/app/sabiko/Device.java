package app.sabiko;

import android.app.UiModeManager;
import android.content.Context;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.os.Build;
import android.provider.Settings;
import android.text.TextUtils;

/** What Sabiko runs on. */
final class Device {
    private Device() {
    }

    static boolean isTv(Context context) {
        UiModeManager mode = (UiModeManager) context.getSystemService(Context.UI_MODE_SERVICE);
        PackageManager has = context.getPackageManager();
        return (mode != null && mode.getCurrentModeType() == Configuration.UI_MODE_TYPE_TELEVISION)
                || has.hasSystemFeature(PackageManager.FEATURE_LEANBACK)
                || has.hasSystemFeature("amazon.hardware.fire_tv");
    }

    /** What the user calls it, for the other computers at home. */
    static String name(Context context) {
        String name = null;
        if (Build.VERSION.SDK_INT >= 25) {
            name = Settings.Global.getString(context.getContentResolver(), Settings.Global.DEVICE_NAME);
        }
        if (isBlank(name)) name = Settings.Secure.getString(context.getContentResolver(), "bluetooth_name");
        if (isBlank(name)) name = Build.MODEL;
        return isBlank(name) ? "Android" : name.trim();
    }

    private static boolean isBlank(String text) {
        return text == null || text.trim().isEmpty();
    }

    /** All that matters when something doesn't work on it. */
    static String describe() {
        return "Android " + Build.VERSION.RELEASE + " (API " + Build.VERSION.SDK_INT + "), "
                + Build.MANUFACTURER + " " + Build.MODEL + ", " + TextUtils.join("/", Build.SUPPORTED_ABIS);
    }
}
