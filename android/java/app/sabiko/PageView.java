package app.sabiko;

import android.annotation.SuppressLint;
import android.annotation.TargetApi;
import android.app.Activity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.net.Uri;
import android.util.Log;
import android.webkit.CookieManager;
import android.webkit.JavascriptInterface;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceError;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Toast;

/** Sabiko's page, which is all the user sees. */
@SuppressLint("ViewConstructor")
final class PageView extends WebView {
    /** What the page's own code can call, as `SabikoApp` (page/shell.js). */
    interface App {
        void video(String json);

        String videoFacts();

        void install();

        void saving();

        void fillScreen(boolean isFull);
    }

    /** What the activity hears of it. */
    interface Listener {
        void onOpened();

        void onFailed(String why);

        /** Another page starts: what the last one played is over. */
        void onLeft();

        /** Android ended the process that draws it. */
        void onCrashed();
    }

    private static final int PICK_FILE = 1;

    private final Activity activity;
    private final Listener listener;
    private boolean hasFailed;
    private ValueCallback<Uri[]> picked;

    @SuppressLint({"SetJavaScriptEnabled", "AddJavascriptInterface"})
    PageView(Activity activity, App app, Listener listener) {
        super(activity);
        this.activity = activity;
        this.listener = listener;
        // Videos play behind it.
        setBackgroundColor(Color.TRANSPARENT);
        WebSettings settings = getSettings();
        settings.setJavaScriptEnabled(true);
        settings.setDomStorageEnabled(true);
        settings.setMediaPlaybackRequiresUserGesture(false);
        settings.setAllowFileAccess(false);
        settings.setAllowContentAccess(false);
        // The page says how wide it wants to be on a TV.
        settings.setUseWideViewPort(true);
        settings.setLoadWithOverviewMode(true);
        settings.setSupportZoom(false);
        boolean isTv = Device.isTv(activity);
        if (isTv) settings.setTextZoom(100);
        // Every frame in the page has it, also an extension's.
        addJavascriptInterface(new Bridge(app, isTv, Video.isAvailable()), "SabikoApp");
        setWebViewClient(new Client());
        setWebChromeClient(new Chrome());
    }

    void open(Program program) {
        hasFailed = false;
        // Shows that it's the app that asks.
        CookieManager cookies = CookieManager.getInstance();
        cookies.setAcceptCookie(true);
        cookies.setCookie(Program.ADDRESS, "sabiko_app=" + program.key + "; Path=/; HttpOnly; SameSite=Strict");
        loadUrl(Program.ADDRESS + "/");
    }

    /** Calls one of the page's own functions for the app. */
    void call(String name, String argument) {
        evaluateJavascript("window.sabiko&&sabiko." + name + "(" + argument + ")", null);
    }

    /** The answer to {@link Chrome#onShowFileChooser}. */
    void onPicked(int request, int result, Intent data) {
        if (request != PICK_FILE || picked == null) return;
        picked.onReceiveValue(WebChromeClient.FileChooserParams.parseResult(result, data));
        picked = null;
    }

    /** Everything else opens in a browser: only our page may talk to the app. */
    private boolean leavesFor(Uri address) {
        if (address.toString().startsWith(Program.ADDRESS + "/")) return false;
        try {
            activity.startActivity(new Intent(Intent.ACTION_VIEW, address));
        } catch (ActivityNotFoundException e) {
            Toast.makeText(activity, "No app here opens " + address.getHost(), Toast.LENGTH_LONG).show();
        }
        return true;
    }

    private final class Client extends WebViewClient {
        @Override
        public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
            return leavesFor(request.getUrl());
        }

        @SuppressWarnings("deprecation") // The only one before Android 7.
        @Override
        public boolean shouldOverrideUrlLoading(WebView view, String address) {
            return leavesFor(Uri.parse(address));
        }

        @Override
        public void onPageStarted(WebView view, String address, Bitmap icon) {
            listener.onLeft();
        }

        @Override
        public void onPageFinished(WebView view, String address) {
            // That's also called for the WebView's own page about an error.
            if (!hasFailed && address.startsWith(Program.ADDRESS)) listener.onOpened();
        }

        @TargetApi(23)
        @Override
        public void onReceivedError(WebView view, WebResourceRequest request, WebResourceError error) {
            if (!request.isForMainFrame()) return;
            hasFailed = true;
            listener.onFailed(String.valueOf(error.getDescription()));
        }

        @TargetApi(26)
        @Override
        public boolean onRenderProcessGone(WebView view, RenderProcessGoneDetail detail) {
            Log.w(Program.TAG, detail.didCrash() ? "the page crashed" : "Android ended the page");
            listener.onCrashed();
            return true;
        }
    }

    private final class Chrome extends WebChromeClient {
        /** Instead of Android's grey one with a play button. */
        @Override
        public Bitmap getDefaultVideoPoster() {
            return Bitmap.createBitmap(1, 1, Bitmap.Config.ARGB_8888);
        }

        @Override
        public boolean onShowFileChooser(WebView view, ValueCallback<Uri[]> callback, FileChooserParams params) {
            if (picked != null) picked.onReceiveValue(null);
            picked = callback;
            try {
                activity.startActivityForResult(params.createIntent(), PICK_FILE);
                return true;
            } catch (ActivityNotFoundException e) {
                Toast.makeText(activity, "There's no app here to choose files with.", Toast.LENGTH_LONG).show();
                picked = null;
                return false;
            }
        }
    }

    /**
     * Called on a thread of the WebView's. What does something only listens to
     * who shows the pass, which only the page itself is told.
     */
    private final class Bridge {
        private final String pass = Secret.make();
        private final App app;
        private final boolean isTv;
        private final boolean hasVideo;

        Bridge(App app, boolean isTv, boolean hasVideo) {
            this.app = app;
            this.isTv = isTv;
            this.hasVideo = hasVideo;
        }

        @JavascriptInterface
        public boolean isTv() {
            return isTv;
        }

        @JavascriptInterface
        public boolean hasVideo() {
            return hasVideo;
        }

        /** Whichever frame asks, only the page around them hears the answer. */
        @JavascriptInterface
        public void askForPass() {
            post(() -> call("givePass", "'" + pass + "'"));
        }

        @JavascriptInterface
        public void video(String shown, String json) {
            if (Secret.isSame(pass, shown)) post(() -> app.video(json));
        }

        @JavascriptInterface
        public String videoFacts(String shown) {
            return Secret.isSame(pass, shown) ? app.videoFacts() : "{}";
        }

        @JavascriptInterface
        public void install(String shown) {
            if (Secret.isSame(pass, shown)) post(app::install);
        }

        @JavascriptInterface
        public void saving(String shown) {
            if (Secret.isSame(pass, shown)) post(app::saving);
        }

        @JavascriptInterface
        public void fillScreen(String shown, boolean isFull) {
            if (Secret.isSame(pass, shown)) post(() -> app.fillScreen(isFull));
        }
    }
}
