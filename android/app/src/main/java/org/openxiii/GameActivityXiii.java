package org.openxiii;

import android.content.ActivityNotFoundException;
import android.content.Context;
import android.content.Intent;
import android.database.Cursor;
import android.graphics.Color;
import android.graphics.PixelFormat;
import android.net.Uri;
import android.net.wifi.WifiManager;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.os.ParcelFileDescriptor;
import android.provider.DocumentsContract;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowManager;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.TextView;

import androidx.core.view.WindowCompat;
import androidx.core.view.WindowInsetsCompat;
import androidx.core.view.WindowInsetsControllerCompat;

import com.google.androidgamesdk.GameActivity;

/**
 * The game: GameActivity loads libopenxiii.so (android_main, crates/openxiii-android) and gives it
 * its surface; the touch controls are laid over it.
 */
public class GameActivityXiii extends GameActivity {
    private TouchControls controls;
    /** Phone's keyboard for the menus' text fields. */
    private TextKeyboard keyboard;
    private Gamepads gamepads;
    /** Shown over the game until its first image: a turning wheel and, while the menus'
     * pictures are made, their percent (a first launch can take a minute or more). */
    private View loadingScreen;
    private TextView loadingPercent;
    /** Wi-Fi UDP broadcasts received while playing (local network game search). */
    private WifiManager.MulticastLock multicast;
    /** Lines of the game image (see onCreate). */
    private static final int RENDER_HEIGHT = 600;
    /** The screen in landscape (pixels). */
    private int screenW, screenH;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        writeLastExits();
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        if (Build.VERSION.SDK_INT >= 28) {
            getWindow().getAttributes().layoutInDisplayCutoutMode =
                    WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
        }
        hideSystemBars();
        preferHighestRefreshRate();
        // Black around a game image narrower than the screen (a 4:3 resolution).
        getWindow().getDecorView().setBackgroundColor(Color.BLACK);
        // Game image of RENDER_HEIGHT lines, scaled up to the screen by the phone (like a monitor
        // showing XIII.ini's 800 × 600 in fullscreen): menus at their intended size and less work.
        // Same aspect ratio as the screen. The game then asks for the resolution of its ini or of
        // its Video menu (watchCapture, applySurface).
        android.util.DisplayMetrics dm = new android.util.DisplayMetrics();
        getWindowManager().getDefaultDisplay().getRealMetrics(dm);
        screenW = Math.max(dm.widthPixels, dm.heightPixels);
        screenH = Math.min(dm.widthPixels, dm.heightPixels);
        try {
            NativeInput.screenSize(screenW, screenH);
        } catch (UnsatisfiedLinkError e) {
            // No game library: the image stays as below.
        }
        // The game's surface is opaque: some Vulkan drivers (Adreno) offer no opaque composite
        // alpha mode, and the alpha the 3D world writes (not 1 everywhere, as in Direct3D) then
        // showed the black window behind it. Set before the surface is created.
        mSurfaceView.getHolder().setFormat(PixelFormat.OPAQUE);
        if (screenH > RENDER_HEIGHT) {
            mSurfaceView.getHolder().setFixedSize(Math.round(screenW * (float) RENDER_HEIGHT / screenH), RENDER_HEIGHT);
        }
        // Where the game image is on the screen, for the fingers (screen pixels, as TouchControls
        // sends them): after each layout, as a finger lands and at each poll.
        mSurfaceView.addOnLayoutChangeListener((v, l, t, r, b, ol, ot, or, ob) -> reportViewRect());
        controls = new TouchControls(this);
        controls.setBeforeDown(this::reportViewRect);
        addContentView(controls, new ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        controls.setControlsShown(false);
        loadingScreen = makeLoadingScreen();
        addContentView(loadingScreen, new ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        keyboard = new TextKeyboard(this);
        controls.setKeyboard(keyboard);
        addContentView(keyboard, new ViewGroup.LayoutParams(1, 1));
        // Console's bar: centred, below the top row of touch controls, above the keyboard.
        FrameLayout.LayoutParams barPlace = new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT,
                Gravity.TOP | Gravity.CENTER_HORIZONTAL);
        barPlace.topMargin = Math.round(84 * getResources().getDisplayMetrics().density);
        addContentView(keyboard.bar(), barPlace);
        handler.post(watchCapture);
        gamepads = new Gamepads(this);
        // With a gamepad, only the Edit button of the touch controls stays on the screen.
        gamepads.setListener(any -> controls.setGamepadMode(any));
        try {
            WifiManager wifi = (WifiManager) getApplicationContext().getSystemService(Context.WIFI_SERVICE);
            if (wifi != null) {
                multicast = wifi.createMulticastLock("openxiii-lan");
                multicast.setReferenceCounted(false);
                multicast.acquire();
            }
        } catch (RuntimeException e) {
            multicast = null;
        }
    }

    /** Black screen with a turning wheel in the middle and the percent below it (no words:
     * the same in every language). */
    private View makeLoadingScreen() {
        LinearLayout box = new LinearLayout(this);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setGravity(Gravity.CENTER);
        box.setBackgroundColor(Color.BLACK);
        // Touches while loading go nowhere.
        box.setClickable(true);
        ProgressBar wheel = new ProgressBar(this, null, android.R.attr.progressBarStyleLarge);
        wheel.setIndeterminate(true);
        box.addView(wheel);
        loadingPercent = new TextView(this);
        loadingPercent.setTextColor(Color.WHITE);
        loadingPercent.setTextSize(android.util.TypedValue.COMPLEX_UNIT_SP, 20);
        loadingPercent.setGravity(Gravity.CENTER);
        loadingPercent.setPadding(0, Math.round(16 * getResources().getDisplayMetrics().density), 0, 0);
        box.addView(loadingPercent);
        return box;
    }

    /** The loading screen follows the game's startup (NativeInput.loading). */
    private void updateLoadingScreen() {
        if (loadingScreen == null || loadingScreen.getVisibility() == View.GONE) return;
        int state;
        try {
            state = NativeInput.loading();
        } catch (UnsatisfiedLinkError e) {
            state = -1;
        }
        if (state == -1) {
            loadingScreen.setVisibility(View.GONE);
        } else if (state >= 0) {
            loadingPercent.setText(state + " %");
        }
    }

    private final int[] viewOnScreen = new int[2];

    /** Tells the game where its image is on the screen (NativeInput.viewRect, screen pixels). */
    private void reportViewRect() {
        int w = mSurfaceView.getWidth(), h = mSurfaceView.getHeight();
        if (w <= 0 || h <= 0) return;
        mSurfaceView.getLocationOnScreen(viewOnScreen);
        try {
            NativeInput.viewRect(viewOnScreen[0], viewOnScreen[1], w, h);
        } catch (UnsatisfiedLinkError e) {
            // No game library.
        }
    }

    /** Controls shown while playing (mouse captured); in the menus, the finger is the cursor. */
    private final Handler handler = new Handler(Looper.getMainLooper());
    private final Runnable watchCapture = new Runnable() {
        @Override
        public void run() {
            boolean captured;
            try {
                captured = NativeInput.captured();
            } catch (UnsatisfiedLinkError e) {
                captured = false;
            }
            if (!controls.isEditing()) controls.setControlsShown(captured);
            controls.pollChat();
            int multiplayer;
            try {
                multiplayer = NativeInput.multiplayer();
            } catch (UnsatisfiedLinkError e) {
                multiplayer = 0;
            }
            controls.setMultiplayer(multiplayer);
            boolean scores;
            try {
                scores = multiplayer != 0 && NativeInput.scoresShown();
            } catch (UnsatisfiedLinkError e) {
                scores = false;
            }
            controls.setScoresShown(scores);
            reportViewRect();
            long wanted;
            try {
                wanted = NativeInput.wantedSurface();
            } catch (UnsatisfiedLinkError e) {
                wanted = 0;
            }
            if (wanted != 0) applySurface((int) (wanted >>> 32), (int) (wanted & 0xFFFFFFFFL));
            keyboard.poll();
            updateLoadingScreen();
            boolean pick;
            try {
                pick = NativeInput.wantedFolderPicker();
            } catch (UnsatisfiedLinkError e) {
                pick = false;
            }
            if (pick) pickFolder();
            handler.postDelayed(this, 200);
        }
    };

    /**
     * Why the game's last processes ended (a crash, the system reclaiming memory, an ANR, a normal
     * quit), as Android recorded it, in Android/data/org.openxiii/files/last-exits.txt and OpenXIII/last-exits.txt: a file a
     * player can open from a computer and send back, next to OpenXIII-previous.log.
     */
    private void writeLastExits() {
        if (Build.VERSION.SDK_INT < 30) return;
        try {
            android.app.ActivityManager am = (android.app.ActivityManager) getSystemService(Context.ACTIVITY_SERVICE);
            java.util.List<android.app.ApplicationExitInfo> exits = am.getHistoricalProcessExitReasons(getPackageName(), 0, 8);
            java.io.File dir = getExternalFilesDir(null);
            if (dir == null) return;
            StringBuilder s = new StringBuilder();
            java.text.SimpleDateFormat when = new java.text.SimpleDateFormat("yyyy-MM-dd HH:mm:ss", java.util.Locale.ROOT);
            for (android.app.ApplicationExitInfo e : exits) {
                s.append(when.format(new java.util.Date(e.getTimestamp())))
                        .append(" process=").append(e.getProcessName())
                        .append(" reason=").append(exitReason(e.getReason()))
                        .append(" status=").append(e.getStatus())
                        .append(" importance=").append(e.getImportance())
                        .append(" pss=").append(e.getPss() / 1024).append("MB")
                        .append(" rss=").append(e.getRss() / 1024).append("MB")
                        .append(" description=").append(e.getDescription())
                        .append('\n');
                // A native crash's tombstone, or an ANR's traces: their beginning.
                if (Build.VERSION.SDK_INT >= 31 && (e.getReason() == android.app.ApplicationExitInfo.REASON_CRASH_NATIVE
                        || e.getReason() == android.app.ApplicationExitInfo.REASON_ANR)) {
                    try (java.io.InputStream in = e.getTraceInputStream()) {
                        if (in != null) {
                            byte[] b = new byte[24 * 1024];
                            int n = 0, r;
                            while (n < b.length && (r = in.read(b, n, b.length - n)) > 0) n += r;
                            s.append(new String(b, 0, n, java.nio.charset.StandardCharsets.UTF_8)).append("\n----\n");
                        }
                    } catch (Exception ignored) {
                    }
                }
            }
            byte[] text = s.toString().getBytes(java.nio.charset.StandardCharsets.UTF_8);
            try (java.io.FileOutputStream out = new java.io.FileOutputStream(new java.io.File(dir, "last-exits.txt"))) {
                out.write(text);
            }
            // A copy in the shared OpenXIII folder (that of Mods): some phones do not show
            // Android/data over USB.
            java.io.File shared = new java.io.File(android.os.Environment.getExternalStorageDirectory(), "OpenXIII");
            if (shared.isDirectory() || shared.mkdirs()) {
                try (java.io.FileOutputStream out = new java.io.FileOutputStream(new java.io.File(shared, "last-exits.txt"))) {
                    out.write(text);
                } catch (Exception ignored) {
                }
            }
        } catch (Exception ignored) {
        }
    }

    private static String exitReason(int r) {
        switch (r) {
            case 1: return "exit-self";
            case 2: return "signaled";
            case 3: return "low-memory";
            case 4: return "crash-java";
            case 5: return "crash-native";
            case 6: return "anr";
            case 7: return "initialization-failure";
            case 8: return "permission-change";
            case 9: return "excessive-resource-usage";
            case 10: return "user-requested";
            case 11: return "user-stopped";
            case 12: return "dependency-died";
            case 13: return "other";
            case 14: return "freezer";
            case 15: return "package-state-change";
            case 16: return "package-updated";
            default: return "unknown(" + r + ")";
        }
    }

    /** Request code of the system's folder picker opened for the game. */
    private static final int PICK_FOLDER = 13;

    /** The system's folder picker, for a folder the game reads where it is (never copied). */
    private void pickFolder() {
        Intent i = new Intent(Intent.ACTION_OPEN_DOCUMENT_TREE);
        try {
            startActivityForResult(i, PICK_FOLDER);
        } catch (ActivityNotFoundException e) {
            NativeInput.pickedFolderEnd(false, -1);
        }
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        if (requestCode != PICK_FOLDER) {
            super.onActivityResult(requestCode, resultCode, data);
            return;
        }
        final Uri tree = resultCode == RESULT_OK && data != null ? data.getData() : null;
        if (tree == null) {
            NativeInput.pickedFolderEnd(false, -1);
            return;
        }
        // The provider's queries may be slow (a memory card): off the interface's thread.
        new Thread(() -> answerFolder(tree), "pick-folder").start();
    }

    /**
     * Gives the game the files it wants from the chosen folder `tree` (NativeInput.folderFiles):
     * from the folder itself when it holds the first one, else from the one folder in it that
     * does; with neither, the folder's one .iso image.
     */
    private void answerFolder(Uri tree) {
        String[] wanted = NativeInput.folderFiles().split("\n");
        DocumentFolder root = new DocumentFolder(tree, DocumentsContract.getTreeDocumentId(tree));
        DocumentFolder build = null;
        if (root.child(wanted[0]) != null) {
            build = root;
        } else {
            for (String[] c : root.children()) {
                if (!DocumentsContract.Document.MIME_TYPE_DIR.equals(c[2])) continue;
                DocumentFolder inner = new DocumentFolder(tree, c[0]);
                if (inner.child(wanted[0]) != null) {
                    if (build != null) {
                        build = null;
                        break;
                    }
                    build = inner;
                }
            }
        }
        int image = -1;
        if (build != null) {
            for (String path : wanted) NativeInput.pickedFolderFile(build.open(path));
        } else {
            String found = null;
            int images = 0;
            for (String[] c : root.children()) {
                if (c[1].toLowerCase(java.util.Locale.ROOT).endsWith(".iso") && !DocumentsContract.Document.MIME_TYPE_DIR.equals(c[2])) {
                    images++;
                    found = c[0];
                }
            }
            if (images == 1) image = root.openDocument(found);
        }
        NativeInput.pickedFolderEnd(true, image);
    }

    /** A folder of a tree the player chose (Storage Access Framework), by its document id. */
    private final class DocumentFolder {
        final Uri tree;
        final String id;

        DocumentFolder(Uri tree, String id) {
            this.tree = tree;
            this.id = id;
        }

        /** Its entries: document id, display name, MIME type. */
        java.util.List<String[]> children() {
            java.util.List<String[]> out = new java.util.ArrayList<>();
            Uri uri = DocumentsContract.buildChildDocumentsUriUsingTree(tree, id);
            String[] columns = {
                DocumentsContract.Document.COLUMN_DOCUMENT_ID,
                DocumentsContract.Document.COLUMN_DISPLAY_NAME,
                DocumentsContract.Document.COLUMN_MIME_TYPE,
            };
            try (Cursor c = getContentResolver().query(uri, columns, null, null, null)) {
                while (c != null && c.moveToNext()) out.add(new String[] {c.getString(0), c.getString(1), c.getString(2)});
            } catch (Exception e) {
                // An unreadable folder has no entries.
            }
            return out;
        }

        /** The id of its entry named `name` (any case), or null. */
        String child(String name) {
            for (String[] c : children()) {
                if (c[1] != null && c[1].equalsIgnoreCase(name)) return c[0];
            }
            return null;
        }

        /** The file at `path` ("SOUNDS/PS2/FIX.HX2", any case) opened for reading, or -1. */
        int open(String path) {
            String doc = id;
            for (String part : path.split("/")) {
                doc = new DocumentFolder(tree, doc).child(part);
                if (doc == null) return -1;
            }
            return openDocument(doc);
        }

        /** The document `doc` of the tree opened for reading, or -1. */
        int openDocument(String doc) {
            try {
                ParcelFileDescriptor p = getContentResolver().openFileDescriptor(DocumentsContract.buildDocumentUriUsingTree(tree, doc), "r");
                return p == null ? -1 : p.detachFd();
            } catch (Exception e) {
                return -1;
            }
        }
    }

    /**
     * The game image becomes w × h pixels (a resolution of the game's Video menu), shown as a
     * monitor keeping the aspect ratio would: as large as the screen allows, centred, black
     * around it (a 4:3 image on a wide phone has bars on its left and right).
     */
    private void applySurface(int w, int h) {
        if (w <= 0 || h <= 0) return;
        mSurfaceView.getHolder().setFixedSize(w, h);
        View parent = (View) mSurfaceView.getParent();
        int sw = parent != null && parent.getWidth() > 0 ? parent.getWidth() : screenW;
        int sh = parent != null && parent.getHeight() > 0 ? parent.getHeight() : screenH;
        int vw = sw, vh = sh;
        // A size in the screen's own shape, rounded to whole pixels, fills the screen.
        float image = w / (float) h, screen = sw / (float) sh;
        if (image < screen * 0.99f) {
            vw = Math.round(sh * image);
        } else if (image > screen * 1.01f) {
            vh = Math.round(sw / image);
        }
        ViewGroup.LayoutParams lp = mSurfaceView.getLayoutParams();
        if (lp instanceof FrameLayout.LayoutParams) {
            FrameLayout.LayoutParams f = (FrameLayout.LayoutParams) lp;
            f.width = vw == sw ? ViewGroup.LayoutParams.MATCH_PARENT : vw;
            f.height = vh == sh ? ViewGroup.LayoutParams.MATCH_PARENT : vh;
            f.gravity = Gravity.CENTER;
            mSurfaceView.setLayoutParams(f);
        } else {
            mSurfaceView.setLayoutParams(new FrameLayout.LayoutParams(
                    vw == sw ? ViewGroup.LayoutParams.MATCH_PARENT : vw,
                    vh == sh ? ViewGroup.LayoutParams.MATCH_PARENT : vh, Gravity.CENTER));
        }
    }

    /**
     * Asks the screen's highest refresh rate at its current resolution for the game's window. A
     * phone with several rates (60 / 90 / 120 Hz) otherwise picks one for the app, often the
     * lowest, and a frame a little late waits a whole refresh. The game's own pace (60 steps a
     * second) and its presentation are unchanged.
     */
    private void preferHighestRefreshRate() {
        try {
            android.view.Display display = getWindowManager().getDefaultDisplay();
            android.view.Display.Mode current = display.getMode();
            android.view.Display.Mode best = current;
            for (android.view.Display.Mode m : display.getSupportedModes()) {
                if (m.getPhysicalWidth() == current.getPhysicalWidth()
                        && m.getPhysicalHeight() == current.getPhysicalHeight()
                        && m.getRefreshRate() > best.getRefreshRate()) {
                    best = m;
                }
            }
            WindowManager.LayoutParams lp = getWindow().getAttributes();
            lp.preferredDisplayModeId = best.getModeId();
            getWindow().setAttributes(lp);
            android.util.Log.i("OpenXIII", "display: refresh rate " + best.getRefreshRate()
                    + " Hz asked (current " + current.getRefreshRate() + " Hz)");
        } catch (RuntimeException e) {
            android.util.Log.w("OpenXIII", "display: refresh rate not set: " + e);
        }
        // The game reads the screen's rate (winit does not know it on Android): now and whenever
        // it changes (the mode asked above taking effect, the phone's own rate switching).
        tellDisplayRate();
        try {
            android.hardware.display.DisplayManager dm =
                    (android.hardware.display.DisplayManager) getSystemService(Context.DISPLAY_SERVICE);
            displayListener = new android.hardware.display.DisplayManager.DisplayListener() {
                @Override public void onDisplayAdded(int id) {}
                @Override public void onDisplayRemoved(int id) {}
                @Override public void onDisplayChanged(int id) { tellDisplayRate(); }
            };
            dm.registerDisplayListener(displayListener, handler);
        } catch (RuntimeException e) {
            displayListener = null;
        }
    }

    private android.hardware.display.DisplayManager.DisplayListener displayListener;

    private void tellDisplayRate() {
        try {
            float hz = getWindowManager().getDefaultDisplay().getRefreshRate();
            NativeInput.displayRate(hz);
            android.util.Log.i("OpenXIII", "display: refresh rate " + hz + " Hz");
        } catch (RuntimeException | UnsatisfiedLinkError e) {
            // No game library or no display: the game keeps its own rates.
        }
    }

    /** GameKeepAlive started by onStop and not stopped since. */
    private boolean keptAlive;

    /** The game leaves the screen (home screen, another app): its process is kept alive, so that
     * the player comes back to the same game (GameKeepAlive). */
    @Override
    protected void onStop() {
        super.onStop();
        if (!isFinishing() && !keptAlive) keptAlive = GameKeepAlive.start(this);
    }

    @Override
    protected void onResume() {
        super.onResume();
        stopKeepAlive();
        if (controls != null) controls.setGyroAllowed(true);
    }

    /** The gyroscope (Edit panel's option) is read only while the game is on the screen. */
    @Override
    protected void onPause() {
        if (controls != null) controls.setGyroAllowed(false);
        super.onPause();
    }

    private void stopKeepAlive() {
        if (!keptAlive) return;
        keptAlive = false;
        GameKeepAlive.stop(this);
    }

    @Override
    public void onTrimMemory(int level) {
        super.onTrimMemory(level);
        try {
            NativeInput.trimMemory(level);
        } catch (UnsatisfiedLinkError e) {
            // The game's library is not loaded yet.
        }
    }

    @Override
    protected void onDestroy() {
        stopKeepAlive();
        handler.removeCallbacks(watchCapture);
        if (displayListener != null) {
            ((android.hardware.display.DisplayManager) getSystemService(Context.DISPLAY_SERVICE))
                    .unregisterDisplayListener(displayListener);
        }
        if (gamepads != null) gamepads.close();
        if (multicast != null && multicast.isHeld()) multicast.release();
        super.onDestroy();
    }

    @Override
    public void onWindowFocusChanged(boolean hasFocus) {
        super.onWindowFocusChanged(hasFocus);
        if (hasFocus) {
            hideSystemBars();
        } else if (controls != null) {
            controls.releaseAll();
        }
    }

    /** Android Back: Escape, which opens the game menu or goes back in the menus. */
    @Override
    public boolean dispatchKeyEvent(KeyEvent event) {
        if (gamepads != null && gamepads.onKey(event)) return true;
        if (event.getKeyCode() == KeyEvent.KEYCODE_BACK) {
            // The console left open with its keyboard hidden: Back closes it, not the game's menu.
            if (keyboard != null && keyboard.consoleOpen()) {
                if (event.getAction() == KeyEvent.ACTION_UP) keyboard.closeConsole();
                return true;
            }
            if (event.getAction() == KeyEvent.ACTION_DOWN && event.getRepeatCount() == 0) {
                NativeInput.key(0x1B, true);
            } else if (event.getAction() == KeyEvent.ACTION_UP) {
                NativeInput.key(0x1B, false);
            }
            return true;
        }
        return super.dispatchKeyEvent(event);
    }

    /** A tap on a menu text field brings back the keyboard closed by the player. */
    @Override
    public boolean dispatchTouchEvent(MotionEvent event) {
        if (keyboard != null && event.getActionMasked() == MotionEvent.ACTION_UP) keyboard.onTap();
        return super.dispatchTouchEvent(event);
    }

    /** Sticks and triggers of a gamepad. */
    @Override
    public boolean dispatchGenericMotionEvent(MotionEvent event) {
        if (gamepads != null && gamepads.onMotion(event)) return true;
        return super.dispatchGenericMotionEvent(event);
    }

    private void hideSystemBars() {
        View decor = getWindow().getDecorView();
        WindowCompat.setDecorFitsSystemWindows(getWindow(), false);
        WindowInsetsControllerCompat c = WindowCompat.getInsetsController(getWindow(), decor);
        c.hide(WindowInsetsCompat.Type.systemBars());
        c.setSystemBarsBehavior(WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
    }
}
