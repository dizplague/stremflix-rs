package io.github.stremflix.tv;

import android.app.AlertDialog;
import android.app.NativeActivity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.graphics.PixelFormat;
import android.net.Uri;
import android.os.Bundle;
import android.os.SystemClock;
import android.system.ErrnoException;
import android.system.Os;
import android.text.InputType;
import android.view.Gravity;
import android.view.Surface;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.View;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputMethodManager;
import android.widget.EditText;
import android.widget.FrameLayout;

/** Hosts the Rust app (src/main.rs, android_main) and does for it what only Java can. The other end is src/tv.rs. */
public class TvActivity extends NativeActivity {
    static {
        // NativeActivity loads it too, but only this makes the native methods below resolve.
        System.loadLibrary("stremflix_tv");
    }

    private native void onText(String text);

    private native void onLink(String link);

    private native void onAway();

    /** The video surface is about to go (the app left the screen): mpv must stop drawing into it before this returns. */
    private native void onVideoGone();

    /** The video surface is back after {@link #onVideoGone}. */
    private native void onVideoBack();

    private AlertDialog keyboard;

    /**
     * Where mpv puts the picture (`vo=mediacodec_embed`): the TV's decoder writes each frame straight into this surface
     * and the display hardware shows it, with no copy and no OpenGL pass. It sits under the app's own (translucent)
     * window, which leaves a transparent hole where the video goes and draws the controls on top.
     */
    private SurfaceView video;
    private final Object videoLock = new Object();
    private Surface videoSurface;
    /** The surface went away while a video used it, so its return is reported too. */
    private boolean videoLost;

    @Override
    protected void onCreate(Bundle state) {
        try {
            Os.setenv("HOME", getFilesDir().getPath(), true);
            Os.setenv("STREMFLIX_RS_DATA", getFilesDir().getPath() + "/stremflix-rs", true);
            Os.setenv("TMPDIR", getCacheDir().getPath(), true);
        } catch (ErrnoException e) {
            throw new IllegalStateException(e);
        }
        super.onCreate(state);
        // NativeActivity asks for an opaque RGB_565 window; the video shows through where the UI is transparent.
        getWindow().setFormat(PixelFormat.TRANSLUCENT);
        video = new SurfaceView(this);
        video.getHolder().addCallback(new SurfaceHolder.Callback() {
            @Override
            public void surfaceCreated(SurfaceHolder holder) {
                boolean back;
                synchronized (videoLock) {
                    videoSurface = holder.getSurface();
                    back = videoLost;
                    videoLost = false;
                    videoLock.notifyAll();
                }
                if (back) {
                    onVideoBack();
                }
            }

            @Override
            public void surfaceChanged(SurfaceHolder holder, int format, int width, int height) {
            }

            @Override
            public void surfaceDestroyed(SurfaceHolder holder) {
                boolean shown = video.getVisibility() == View.VISIBLE;
                if (shown) {
                    onVideoGone();
                }
                synchronized (videoLock) {
                    videoSurface = null;
                    videoLost = shown;
                }
            }
        });
        video.setVisibility(View.GONE);
        addContentView(video, new FrameLayout.LayoutParams(1, 1, Gravity.TOP | Gravity.START));
        if (state == null) {
            link(getIntent());
        }
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        link(intent);
    }

    @Override
    protected void onPause() {
        onAway();
        super.onPause();
    }

    private void link(Intent intent) {
        if (Intent.ACTION_VIEW.equals(intent.getAction()) && intent.getDataString() != null) {
            onLink(intent.getDataString());
        }
    }

    // Called from Rust, on its own thread.

    void keepScreenOn(boolean on) {
        runOnUiThread(() -> {
            if (on) {
                getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            } else {
                getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            }
        });
    }

    /** Shows the video surface and waits up to 3 s for it; null if it doesn't come. Not on the UI thread. */
    Surface showVideo() {
        runOnUiThread(() -> video.setVisibility(View.VISIBLE));
        synchronized (videoLock) {
            long end = SystemClock.uptimeMillis() + 3000;
            while (videoSurface == null || !videoSurface.isValid()) {
                long left = end - SystemClock.uptimeMillis();
                if (left <= 0) {
                    return null;
                }
                try {
                    videoLock.wait(left);
                } catch (InterruptedException e) {
                    Thread.currentThread().interrupt();
                    return null;
                }
            }
            return videoSurface;
        }
    }

    /** The current video surface, without waiting; null while there is none. */
    Surface currentVideo() {
        synchronized (videoLock) {
            return videoSurface != null && videoSurface.isValid() ? videoSurface : null;
        }
    }

    /** Puts the video surface at this rectangle of the window, in pixels; it may reach past the edges (cropped video). */
    void videoRect(int x, int y, int width, int height) {
        runOnUiThread(() -> {
            FrameLayout.LayoutParams lp = (FrameLayout.LayoutParams) video.getLayoutParams();
            if (lp.leftMargin == x && lp.topMargin == y && lp.width == width && lp.height == height) {
                return;
            }
            lp.leftMargin = x;
            lp.topMargin = y;
            lp.width = width;
            lp.height = height;
            video.setLayoutParams(lp);
        });
    }

    /** Takes the video surface away; call once no mpv uses it. */
    void hideVideo() {
        runOnUiThread(() -> video.setVisibility(View.GONE));
    }

    boolean openUrl(String url) {
        try {
            startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(url)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
            return true;
        } catch (ActivityNotFoundException e) {
            return false;
        }
    }

    void editText(String text, boolean password) {
        runOnUiThread(() -> {
            if (isFinishing() || keyboard != null && keyboard.isShowing()) {
                return;
            }
            EditText field = new EditText(this);
            field.setSingleLine(true);
            field.setInputType(InputType.TYPE_CLASS_TEXT
                    | (password ? InputType.TYPE_TEXT_VARIATION_PASSWORD : InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS));
            field.setImeOptions(EditorInfo.IME_ACTION_DONE | EditorInfo.IME_FLAG_NO_EXTRACT_UI);
            field.setText(text);
            field.setSelection(field.length());
            keyboard = new AlertDialog.Builder(this)
                    .setView(field)
                    .setPositiveButton(android.R.string.ok, (d, w) -> onText(field.getText().toString()))
                    .setNegativeButton(android.R.string.cancel, null)
                    .create();
            field.setOnEditorActionListener((v, action, event) -> {
                if (keyboard.isShowing()) {
                    keyboard.dismiss();
                    onText(field.getText().toString());
                }
                return true;
            });
            keyboard.getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE);
            keyboard.show();
            field.requestFocus();
            field.postDelayed(() -> getSystemService(InputMethodManager.class)
                    .showSoftInput(field, InputMethodManager.SHOW_IMPLICIT), 200);
        });
    }
}
