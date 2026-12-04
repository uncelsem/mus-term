package io.github.uncelsem.musterm;

import android.Manifest;
import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.pm.PackageManager;
import android.graphics.Color;
import android.os.Build;
import android.os.Bundle;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.inputmethod.InputMethodManager;
import android.widget.Button;
import android.widget.HorizontalScrollView;
import android.widget.LinearLayout;

import com.termux.terminal.TerminalSession;
import com.termux.terminal.TerminalSessionClient;
import com.termux.view.TerminalView;
import com.termux.view.TerminalViewClient;

import java.io.File;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;

/**
 * Окно-терминал, в котором запускается mus-term. Плеер лежит в APK как libmusic.so
 * (папка нативных библиотек — единственное место, откуда Android разрешает запуск),
 * терминал рисует движок Termux.
 */
public class MainActivity extends Activity implements TerminalSessionClient, TerminalViewClient {
    private static final int PERMISSION_REQUEST = 1;
    private static final String MUSIC_DIR = "/storage/emulated/0/Music";

    private TerminalView terminal;
    private TerminalSession session;
    private float fontSize;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        fontSize = TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, 12, getResources().getDisplayMetrics());

        LinearLayout root = new LinearLayout(this);
        root.setOrientation(LinearLayout.VERTICAL);
        root.setBackgroundColor(Color.BLACK);

        terminal = new TerminalView(this, null);
        terminal.setTerminalViewClient(this);
        terminal.setTextSize((int) fontSize);
        terminal.setFocusableInTouchMode(true);
        root.addView(terminal, new LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, 0, 1f));
        root.addView(extraKeys());
        setContentView(root);

        String permission = Build.VERSION.SDK_INT >= 33
            ? Manifest.permission.READ_MEDIA_AUDIO
            : Manifest.permission.READ_EXTERNAL_STORAGE;
        if (checkSelfPermission(permission) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(new String[]{permission}, PERMISSION_REQUEST);
        } else {
            startPlayer();
        }
    }

    @Override
    public void onRequestPermissionsResult(int requestCode, String[] permissions, int[] results) {
        if (requestCode == PERMISSION_REQUEST) startPlayer();
    }

    private void startPlayer() {
        if (session != null) return;
        String binary = getApplicationInfo().nativeLibraryDir + "/libmusic.so";
        File home = getFilesDir();
        List<String> args = new ArrayList<>();
        args.add("music");
        String cwd = home.getAbsolutePath();
        if (new File(MUSIC_DIR).isDirectory()) {
            args.add(MUSIC_DIR);
            cwd = MUSIC_DIR;
        }
        String[] env = {
            "HOME=" + home.getAbsolutePath(),
            "TMPDIR=" + getCacheDir().getAbsolutePath(),
            "TERM=xterm-256color",
            "COLORTERM=truecolor",
            "LANG=en_US.UTF-8",
            "PATH=/system/bin",
            "ANDROID_ROOT=" + System.getenv("ANDROID_ROOT"),
            "ANDROID_DATA=" + System.getenv("ANDROID_DATA"),
        };
        session = new TerminalSession(binary, cwd, args.toArray(new String[0]), env, 1000, this);
        terminal.attachSession(session);
        terminal.requestFocus();
    }

    /** Клавиши, которых нет на экранной клавиатуре телефона. */
    private View extraKeys() {
        LinearLayout row = new LinearLayout(this);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        addKey(row, "⌨", null);
        addKey(row, "ESC", "\033");
        addKey(row, "TAB", "\t");
        addKey(row, "←", "\033[D");
        addKey(row, "↑", "\033[A");
        addKey(row, "↓", "\033[B");
        addKey(row, "→", "\033[C");
        addKey(row, "⏯", " ");
        addKey(row, "⏮", "\033[1;2D");
        addKey(row, "⏭", "\033[1;2C");
        addKey(row, "/", "/");
        addKey(row, "♥", "l");
        addKey(row, "−", "-");
        addKey(row, "+", "+");
        addKey(row, "ВСТАВИТЬ", "paste");
        HorizontalScrollView scroll = new HorizontalScrollView(this);
        scroll.setBackgroundColor(Color.rgb(24, 24, 24));
        scroll.addView(row);
        return scroll;
    }

    private void addKey(LinearLayout row, String label, final String sequence) {
        Button button = new Button(this, null, android.R.attr.borderlessButtonStyle);
        button.setText(label);
        button.setTextColor(Color.WHITE);
        button.setAllCaps(false);
        button.setMinWidth(0);
        button.setMinimumWidth(0);
        button.setOnClickListener(v -> {
            if (sequence == null) {
                InputMethodManager imm = (InputMethodManager) getSystemService(Context.INPUT_METHOD_SERVICE);
                terminal.requestFocus();
                imm.toggleSoftInput(InputMethodManager.SHOW_FORCED, 0);
            } else if (sequence.equals("paste")) {
                onPasteTextFromClipboard(session);
            } else if (session != null) {
                byte[] bytes = sequence.getBytes(StandardCharsets.UTF_8);
                session.write(bytes, 0, bytes.length);
            }
        });
        row.addView(button);
    }

    @Override
    protected void onDestroy() {
        super.onDestroy();
        if (session != null) session.finishIfRunning();
    }

    // TerminalSessionClient

    @Override public void onTextChanged(TerminalSession changedSession) { terminal.onScreenUpdated(); }
    @Override public void onTitleChanged(TerminalSession changedSession) {}
    @Override public void onSessionFinished(TerminalSession finishedSession) { finish(); }

    @Override
    public void onCopyTextToClipboard(TerminalSession s, String text) {
        ClipboardManager clipboard = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
        clipboard.setPrimaryClip(ClipData.newPlainText("mus-term", text));
    }

    @Override
    public void onPasteTextFromClipboard(TerminalSession s) {
        if (s == null || s.getEmulator() == null) return;
        ClipboardManager clipboard = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
        ClipData clip = clipboard.getPrimaryClip();
        if (clip == null || clip.getItemCount() == 0) return;
        CharSequence text = clip.getItemAt(0).coerceToText(this);
        if (text != null) s.getEmulator().paste(text.toString());
    }

    @Override public void onBell(TerminalSession s) {}
    @Override public void onColorsChanged(TerminalSession s) {}
    @Override public void onTerminalCursorStateChange(boolean state) {}
    @Override public Integer getTerminalCursorStyle() { return null; }

    // TerminalViewClient

    @Override
    public float onScale(float scale) {
        // Щипок меняет размер шрифта.
        if (scale < 0.9f || scale > 1.1f) {
            fontSize = Math.max(12f, Math.min(80f, fontSize * scale));
            terminal.setTextSize((int) fontSize);
            return 1.0f;
        }
        return scale;
    }

    @Override public void onSingleTapUp(MotionEvent e) { terminal.requestFocus(); }
    @Override public boolean shouldBackButtonBeMappedToEscape() { return true; }
    @Override public boolean shouldEnforceCharBasedInput() { return true; }
    @Override public boolean shouldUseCtrlSpaceWorkaround() { return false; }
    @Override public boolean isTerminalViewSelected() { return true; }
    @Override public void copyModeChanged(boolean copyMode) {}
    @Override public boolean onKeyDown(int keyCode, KeyEvent e, TerminalSession s) { return false; }
    @Override public boolean onKeyUp(int keyCode, KeyEvent e) { return false; }
    @Override public boolean onLongPress(MotionEvent event) { return false; }
    @Override public boolean readControlKey() { return false; }
    @Override public boolean readAltKey() { return false; }
    @Override public boolean readShiftKey() { return false; }
    @Override public boolean readFnKey() { return false; }
    @Override public boolean onCodePoint(int codePoint, boolean ctrlDown, TerminalSession s) { return false; }
    @Override public void onEmulatorSet() {}

    @Override public void logError(String tag, String message) {}
    @Override public void logWarn(String tag, String message) {}
    @Override public void logInfo(String tag, String message) {}
    @Override public void logDebug(String tag, String message) {}
    @Override public void logVerbose(String tag, String message) {}
    @Override public void logStackTraceWithMessage(String tag, String message, Exception e) {}
    @Override public void logStackTrace(String tag, Exception e) {}
}
