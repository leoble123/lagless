package app.lagless;

import android.Manifest;
import android.app.Activity;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.content.res.ColorStateList;
import android.graphics.drawable.ShapeDrawable;
import android.graphics.drawable.shapes.OvalShape;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.provider.Settings;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.view.Window;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.SeekBar;
import android.widget.TextView;

import org.json.JSONObject;

import java.io.PrintWriter;
import java.io.StringWriter;
import java.util.Locale;

/**
 * lagless on Android: this phone receives the PC's audio. Plain Android views, in the same light,
 * quiet look as the desktop app (off-white page, white cards with hairline edges, near-black
 * text, one small status dot). The audio engine is the same Rust code, called through Engine.
 */
public class MainActivity extends Activity {
    private static final int BG = Color.rgb(244, 244, 242);
    private static final int CARD = Color.WHITE;
    private static final int LINE = Color.rgb(230, 230, 227);
    private static final int TRACK = Color.rgb(228, 228, 225);
    private static final int TEXT = Color.rgb(26, 26, 26);
    private static final int DIM = Color.rgb(118, 118, 122);
    private static final int FAINT = Color.rgb(166, 166, 169);
    private static final int INK = Color.rgb(26, 26, 26);
    private static final int LIVE = Color.rgb(47, 158, 91);
    private static final int WARN = Color.rgb(176, 116, 22);
    private static final int BAD = Color.rgb(194, 65, 58);

    private final Handler ui = new Handler(Looper.getMainLooper());
    private boolean libraryLoaded;
    private boolean started;
    private boolean polling;
    private String deviceName;
    private Typeface regular, semi, light;

    private TextView stateLine, latency, unit, headline, fromLine, hintLine, errorText, volumePct, footer, detailsChevron;
    private ShapeDrawable dot;
    private LinearLayout errorCard, numRow, detailsBody;
    private TextView dLink, dFormat, dBuffer, dJitter, dDrops;
    private Button updateButton;
    private String updateUrl = "";
    private SeekBar volume;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        installCrashScreen();
        Window w = getWindow();
        w.setStatusBarColor(BG);
        w.setNavigationBarColor(BG);
        // Dark status/navigation bar icons on the light page.
        w.getDecorView().setSystemUiVisibility(View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR);
        regular = font("Inter-Regular.ttf", Typeface.NORMAL);
        semi = font("Inter-SemiBold.ttf", Typeface.BOLD);
        light = font("InterDisplay-Light.ttf", Typeface.NORMAL);
        deviceName = deviceName();
        setContentView(buildUi());
        try {
            System.loadLibrary("lagless_android");
            libraryLoaded = true;
        } catch (Throwable t) {
            showError("The audio engine couldn't load on this phone:\n" + t);
        }
    }

    private Typeface font(String file, int fallbackStyle) {
        try {
            return Typeface.createFromAsset(getAssets(), file);
        } catch (RuntimeException e) {
            return Typeface.create("sans-serif", fallbackStyle);
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (libraryLoaded && !started) {
            started = true;
            if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
                requestPermissions(new String[]{Manifest.permission.POST_NOTIFICATIONS}, 1);
            }
            try {
                startForegroundService(new Intent(this, LaglessService.class));
            } catch (RuntimeException e) {
                // Plays fine without it while the screen is on.
            }
            final float vol = prefs().getFloat("volume", 1f);
            new Thread(() -> {
                String err = Engine.start(getApplicationContext(), deviceName, vol);
                if (err != null) ui.post(() -> showError(err));
            }, "engine-start").start();
        }
        if (libraryLoaded && !polling) {
            polling = true;
            ui.post(poll);
        }
    }

    @Override
    protected void onPause() {
        super.onPause();
        polling = false;
        ui.removeCallbacks(poll);
    }

    @Override
    protected void onDestroy() {
        if (isFinishing() && libraryLoaded) {
            Engine.stop();
            stopService(new Intent(this, LaglessService.class));
        }
        super.onDestroy();
    }

    private final Runnable poll = new Runnable() {
        @Override
        public void run() {
            if (!polling) return;
            try {
                render(new JSONObject(Engine.status()));
            } catch (Throwable t) {
                showError("Status: " + t);
            }
            ui.postDelayed(this, 250);
        }
    };

    // ------------------------------------------------------------------ rendering

    private long lastLatencyUpdate;

    private void render(JSONObject s) {
        String phase = s.optString("phase");
        String peer = s.optString("peer");
        String link = s.optString("link");
        double lat = s.optDouble("latency_ms", 0);
        String error = s.optString("error");

        if (!error.isEmpty()) showError(error);

        boolean playing = phase.equals("playing") && lat > 0;
        if (playing) {
            // Refresh the big number once a second so it doesn't flicker.
            long now = System.currentTimeMillis();
            if (now - lastLatencyUpdate > 1000) {
                latency.setText(String.valueOf(Math.round(lat)));
                lastLatencyUpdate = now;
            }
        }
        numRow.setVisibility(playing ? View.VISIBLE : View.GONE);
        headline.setVisibility(playing ? View.GONE : View.VISIBLE);

        int col;
        String label;
        String line = "";
        String hint = "";
        switch (phase) {
            case "playing":
                col = LIVE;
                label = "Live";
                line = "From " + peer + "  ·  " + format(s);
                headline.setText(peer);
                break;
            case "idle":
                col = DIM;
                label = "Connected";
                headline.setText(peer);
                line = "Connected. Nothing playing yet.";
                break;
            case "error":
                col = BAD;
                label = "Problem";
                headline.setText("Something went wrong");
                break;
            default:
                col = FAINT;
                label = "Searching";
                headline.setText("Waiting for your PC");
                hint = "Open lagless on your PC. This phone shows up there as “" + deviceName + "”.";
        }
        boolean live = phase.equals("playing") || phase.equals("idle");
        dot.getPaint().setColor(col);
        dot.invalidateSelf();
        stateLine.setText(live && !link.isEmpty() ? label + "  ·  " + link : label);
        fromLine.setText(line);
        fromLine.setVisibility(line.isEmpty() ? View.GONE : View.VISIBLE);
        hintLine.setText(hint);
        hintLine.setVisibility(hint.isEmpty() ? View.GONE : View.VISIBLE);

        dLink.setText(live ? link + (s.optString("link_name").isEmpty() ? "" : " · " + s.optString("link_name")) : "–");
        dFormat.setText(live ? format(s) + (s.optBoolean("lossless") ? " · lossless" : "") : "–");
        dBuffer.setText(s.optDouble("target_ms", 0) > 0 ? String.format(Locale.ROOT, "%.1f ms (target %.1f)", s.optDouble("buffer_ms"), s.optDouble("target_ms")) : "–");
        dJitter.setText(s.optDouble("jitter_ms", 0) > 0 ? String.format(Locale.ROOT, "%.1f ms", s.optDouble("jitter_ms")) : "–");
        dDrops.setText(s.optInt("fixed") + " repaired · " + s.optInt("lost") + " lost · " + s.optInt("underruns") + " rebuffers");

        footer.setText("lagless " + s.optString("version"));
        String uv = s.optString("update_version");
        updateUrl = s.optString("update_url");
        updateButton.setVisibility(uv.isEmpty() ? View.GONE : View.VISIBLE);
        updateButton.setText("Get " + uv);
    }

    private static String format(JSONObject s) {
        String codec = s.optString("codec");
        int rate = s.optInt("rate");
        String khz = rate % 1000 == 0 ? String.valueOf(rate / 1000) : String.format(Locale.ROOT, "%.1f", rate / 1000.0);
        switch (codec) {
            case "pcm24": return "24-bit / " + khz + " kHz";
            case "pcm16": return "16-bit / " + khz + " kHz";
            case "opus": return "Opus";
            default: return codec.isEmpty() ? "" : codec;
        }
    }

    private void showError(String msg) {
        errorText.setText(msg);
        errorCard.setVisibility(View.VISIBLE);
    }

    // ------------------------------------------------------------------ layout

    private View buildUi() {
        ScrollView scroll = new ScrollView(this);
        scroll.setBackgroundColor(BG);
        scroll.setFillViewport(true);
        LinearLayout col = new LinearLayout(this);
        col.setOrientation(LinearLayout.VERTICAL);
        col.setPadding(dp(20), dp(20), dp(20), dp(24));
        scroll.addView(col);

        TextView title = text("lagless", 19, TEXT, semi);
        col.addView(title);
        space(col, 22);

        // Status: state line with a dot, then the big number (or a headline), then who/what.
        stateLine = text("Starting…", 13, DIM, regular);
        dot = new ShapeDrawable(new OvalShape());
        dot.setIntrinsicWidth(dp(7));
        dot.setIntrinsicHeight(dp(7));
        dot.getPaint().setColor(FAINT);
        stateLine.setCompoundDrawablesRelativeWithIntrinsicBounds(dot, null, null, null);
        stateLine.setCompoundDrawablePadding(dp(8));
        col.addView(stateLine);

        numRow = new LinearLayout(this);
        numRow.setGravity(Gravity.BOTTOM);
        latency = text("–", 64, TEXT, light);
        latency.setIncludeFontPadding(false);
        unit = text(" ms", 18, DIM, regular);
        unit.setPadding(0, 0, 0, dp(9));
        numRow.addView(latency);
        numRow.addView(unit);
        numRow.setPadding(0, dp(6), 0, dp(2));
        numRow.setVisibility(View.GONE);
        col.addView(numRow);

        headline = text("Waiting for your PC", 25, TEXT, semi);
        headline.setPadding(0, dp(12), 0, dp(2));
        col.addView(headline);
        fromLine = text("", 14, DIM, regular);
        fromLine.setPadding(0, dp(4), 0, 0);
        col.addView(fromLine);
        hintLine = text("", 14, DIM, regular);
        hintLine.setPadding(0, dp(6), 0, 0);
        col.addView(hintLine);
        space(col, 24);

        // Volume.
        LinearLayout vcard = card();
        vcard.setPadding(dp(10), dp(10), dp(16), dp(10));
        LinearLayout vrow = new LinearLayout(this);
        vrow.setGravity(Gravity.CENTER_VERTICAL);
        volume = new SeekBar(this);
        volume.setMax(1000);
        volume.setProgress(Math.round(prefs().getFloat("volume", 1f) * 1000));
        volume.setProgressTintList(ColorStateList.valueOf(INK));
        volume.setThumbTintList(ColorStateList.valueOf(INK));
        volume.setProgressBackgroundTintList(ColorStateList.valueOf(TRACK));
        volumePct = text("", 14, DIM, regular);
        volumePct.setMinWidth(dp(44));
        volumePct.setGravity(Gravity.END);
        vrow.addView(volume, new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1));
        vrow.addView(volumePct);
        vcard.addView(vrow);
        col.addView(vcard);
        setPct(volume.getProgress());
        volume.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            @Override public void onProgressChanged(SeekBar b, int p, boolean user) {
                setPct(p);
                if (libraryLoaded) Engine.setVolume(p / 1000f);
            }
            @Override public void onStartTrackingTouch(SeekBar b) {}
            @Override public void onStopTrackingTouch(SeekBar b) {
                prefs().edit().putFloat("volume", b.getProgress() / 1000f).apply();
            }
        });
        space(col, 14);

        // Details, folded away until asked for.
        LinearLayout dcard = card();
        dcard.setPadding(0, 0, 0, 0);
        LinearLayout dhead = new LinearLayout(this);
        dhead.setGravity(Gravity.CENTER_VERTICAL);
        dhead.setPadding(dp(16), dp(14), dp(16), dp(14));
        dhead.addView(text("Details", 15, TEXT, regular), new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1));
        detailsChevron = text("›", 20, FAINT, regular);
        dhead.addView(detailsChevron);
        dcard.addView(dhead);
        detailsBody = new LinearLayout(this);
        detailsBody.setOrientation(LinearLayout.VERTICAL);
        detailsBody.setPadding(dp(16), 0, dp(16), dp(10));
        detailsBody.setVisibility(View.GONE);
        dLink = row(detailsBody, "Link");
        dFormat = row(detailsBody, "Format");
        dBuffer = row(detailsBody, "Buffer");
        dJitter = row(detailsBody, "Arrival jitter");
        dDrops = row(detailsBody, "Dropouts");
        dcard.addView(detailsBody);
        dhead.setOnClickListener(v -> {
            boolean open = detailsBody.getVisibility() != View.VISIBLE;
            detailsBody.setVisibility(open ? View.VISIBLE : View.GONE);
            detailsChevron.animate().rotation(open ? 90 : 0).setDuration(160).start();
        });
        col.addView(dcard);

        // Errors (hidden until there is one).
        errorCard = card();
        errorCard.setVisibility(View.GONE);
        errorText = text("", 13, BAD, regular);
        errorText.setTextIsSelectable(true);
        errorCard.addView(errorText);
        LinearLayout.LayoutParams ep = (LinearLayout.LayoutParams) errorCard.getLayoutParams();
        ep.topMargin = dp(14);
        col.addView(errorCard);

        // Footer: version and update.
        LinearLayout foot = new LinearLayout(this);
        foot.setGravity(Gravity.CENTER_VERTICAL);
        foot.setPadding(dp(4), dp(20), 0, 0);
        footer = text("", 12, FAINT, regular);
        foot.addView(footer, new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1));
        updateButton = new Button(this);
        updateButton.setAllCaps(false);
        updateButton.setTextColor(Color.WHITE);
        updateButton.setTypeface(semi);
        updateButton.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13);
        updateButton.setStateListAnimator(null);
        updateButton.setMinHeight(dp(34));
        updateButton.setMinimumHeight(dp(34));
        GradientDrawable ub = new GradientDrawable();
        ub.setColor(INK);
        ub.setCornerRadius(dp(17));
        updateButton.setBackground(ub);
        updateButton.setPadding(dp(16), 0, dp(16), 0);
        updateButton.setVisibility(View.GONE);
        updateButton.setOnClickListener(v -> {
            if (!updateUrl.isEmpty()) startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(updateUrl)));
        });
        foot.addView(updateButton);
        col.addView(foot);
        return scroll;
    }

    private void setPct(int p) {
        volumePct.setText(Math.round(p / 10f) + "%");
    }

    private void space(LinearLayout parent, int dpHeight) {
        View v = new View(this);
        parent.addView(v, new LinearLayout.LayoutParams(1, dp(dpHeight)));
    }

    private LinearLayout card() {
        LinearLayout c = new LinearLayout(this);
        c.setOrientation(LinearLayout.VERTICAL);
        c.setPadding(dp(16), dp(14), dp(16), dp(14));
        GradientDrawable bg = new GradientDrawable();
        bg.setColor(CARD);
        bg.setCornerRadius(dp(12));
        bg.setStroke(Math.max(1, dp(1)), LINE);
        c.setBackground(bg);
        c.setLayoutParams(new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT));
        return c;
    }

    private TextView row(LinearLayout parent, String key) {
        View sep = new View(this);
        sep.setBackgroundColor(LINE);
        parent.addView(sep, new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, Math.max(1, dp(0.7f))));
        LinearLayout r = new LinearLayout(this);
        r.setPadding(0, dp(11), 0, dp(11));
        TextView k = text(key, 14, DIM, regular);
        TextView v = text("–", 14, TEXT, regular);
        v.setGravity(Gravity.END);
        r.addView(k, new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1));
        r.addView(v, new LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 2));
        parent.addView(r);
        return v;
    }

    private TextView text(String s, float sp, int color, Typeface face) {
        TextView t = new TextView(this);
        t.setText(s);
        t.setTextSize(TypedValue.COMPLEX_UNIT_SP, sp);
        t.setTextColor(color);
        t.setTypeface(face);
        return t;
    }

    private int dp(float v) {
        return Math.round(v * getResources().getDisplayMetrics().density);
    }

    private SharedPreferences prefs() {
        return getSharedPreferences("lagless", MODE_PRIVATE);
    }

    /** The name the user gave the phone ("Galaxy S24 FE"), else the model. */
    private String deviceName() {
        String n = null;
        try {
            n = Settings.Global.getString(getContentResolver(), "device_name");
        } catch (RuntimeException ignored) {
        }
        return n == null || n.trim().isEmpty() ? Build.MODEL : n;
    }

    /** Any uncaught Java error opens the crash screen (its own process) with the details. */
    private void installCrashScreen() {
        Thread.setDefaultUncaughtExceptionHandler((thread, e) -> {
            StringWriter sw = new StringWriter();
            e.printStackTrace(new PrintWriter(sw));
            Intent i = new Intent(getApplicationContext(), CrashActivity.class)
                    .putExtra("text", "lagless on " + Build.MODEL + " (Android " + Build.VERSION.RELEASE + ")\n\n" + sw)
                    .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TASK);
            startActivity(i);
            android.os.Process.killProcess(android.os.Process.myPid());
        });
    }
}
