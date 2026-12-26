package app.sabiko;

import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.Color;
import android.util.TypedValue;
import android.view.Gravity;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.ScrollView;
import android.widget.TextView;

/** What's shown before the page is there, or why it isn't. */
final class StartScreen extends ScrollView {
    private static final int TEXT = Color.rgb(0xf3, 0xea, 0xe4);

    private final LinearLayout box;
    private final ImageView logo;
    private final ProgressBar spinner;
    private final TextView message;

    StartScreen(Context context, Runnable retry) {
        super(context);
        setFillViewport(true);
        setBackgroundColor(context.getResources().getColor(R.color.ground));
        box = new LinearLayout(context);
        box.setOrientation(LinearLayout.VERTICAL);
        logo = new ImageView(context);
        logo.setImageDrawable(context.getApplicationInfo().loadIcon(context.getPackageManager()));
        box.addView(logo, new LinearLayout.LayoutParams(dp(72), dp(72)));
        spinner = new ProgressBar(context);
        spinner.setIndeterminateTintList(ColorStateList.valueOf(context.getResources().getColor(R.color.accent)));
        LinearLayout.LayoutParams place = new LinearLayout.LayoutParams(dp(28), dp(28));
        place.topMargin = dp(28);
        box.addView(spinner, place);
        message = new TextView(context);
        message.setTextColor(TEXT);
        message.setPadding(dp(32), dp(16), dp(32), dp(32));
        // A phone has no OK key.
        message.setOnClickListener(view -> retry.run());
        box.addView(message, new LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT));
        addView(box, new LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT));
        say("Starting Sabiko…");
    }

    private int dp(int size) {
        return Math.round(size * getResources().getDisplayMetrics().density);
    }

    void say(String text) {
        show(text, true);
    }

    /** What went wrong, which may be long: the arrow keys scroll it. */
    void fail(String why) {
        String again = Device.isTv(getContext())
                ? "Press OK to try again, or Back to close it."
                : "Tap here to try again.";
        show("Sabiko couldn't start.\n" + again + "\n\n" + why, false);
        scrollTo(0, 0);
        requestFocus();
    }

    private void show(String text, boolean isWaiting) {
        message.setText(text);
        message.setTextSize(TypedValue.COMPLEX_UNIT_SP, isWaiting ? 18 : 15);
        message.setGravity(isWaiting ? Gravity.CENTER : Gravity.START);
        box.setGravity(isWaiting ? Gravity.CENTER : Gravity.START | Gravity.TOP);
        logo.setVisibility(isWaiting ? VISIBLE : GONE);
        spinner.setVisibility(isWaiting ? VISIBLE : GONE);
        setVisibility(VISIBLE);
    }
}
