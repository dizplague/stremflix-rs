package io.github.stremflix.tv;

import android.app.AlertDialog;
import android.app.NativeActivity;
import android.content.ActivityNotFoundException;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.system.ErrnoException;
import android.system.Os;
import android.text.InputType;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputMethodManager;
import android.widget.EditText;

/** Hosts the Rust app (src/main.rs, android_main) and does for it what only Java can. The other end is src/tv.rs. */
public class TvActivity extends NativeActivity {
    static {
        // NativeActivity loads it too, but only this makes the native methods below resolve.
        System.loadLibrary("stremflix_tv");
    }

    private native void onText(String text);

    private native void onLink(String link);

    private native void onAway();

    private AlertDialog keyboard;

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
