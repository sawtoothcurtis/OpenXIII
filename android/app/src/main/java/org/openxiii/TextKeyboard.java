package org.openxiii;

import android.content.Context;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.os.Handler;
import android.os.Looper;
import android.text.Editable;
import android.text.InputType;
import android.text.Selection;
import android.text.SpannableStringBuilder;
import android.view.KeyEvent;
import android.view.View;
import android.view.inputmethod.BaseInputConnection;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.ExtractedText;
import android.view.inputmethod.ExtractedTextRequest;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;
import android.widget.Button;
import android.widget.HorizontalScrollView;
import android.widget.LinearLayout;
import android.widget.TextView;

/**
 * The phone's keyboard for the menus' text fields (profile name, multiplayer names and
 * passwords): open while such a field has the focus in the game (NativeInput.textField()), as a
 * PC keyboard can type in it. The text typed is sent to the game as the PC's typed characters
 * (WM_CHAR, XIIIEditCtrl.InternalOnKeyType) and Backspace and Enter keys
 * (XIIIEditCtrl.InternalOnKeyEvent): the game keeps its own rules (allowed characters, length).
 * Only the menus: nothing while playing, except the game's console, opened from the Edit panel
 * or as the multiplayer chat line by the Chat button (TouchControls), which is typed into the
 * same way; its line and the recent lines, to recall one with a tap, are shown above the
 * keyboard (the game draws the line under it). In a team game, the chat line's bar has an
 * All / Team switch.
 */
final class TextKeyboard extends View {
    private final InputMethodManager imm;
    private final Handler handler = new Handler(Looper.getMainLooper());
    /** Text shown by the keyboard (its own text box in landscape). */
    private final SpannableStringBuilder editable = new SpannableStringBuilder();
    /** Text the game has, as far as we sent it. */
    private String sent = "";
    /** NativeInput.textField() of the field the keyboard is for (0: none, CONSOLE: the console). */
    private int field;
    /** field of the game's console (textField() is never negative). */
    private static final int CONSOLE = -2;
    /** Console's line and recall buttons, at the top of the screen while the console types. */
    private final HorizontalScrollView bar;
    private final LinearLayout barRow;
    private final TextView barLine;
    /** NativeInput.consoleHistory() the recall buttons were made from. */
    private String barHistory = "";
    /** Chat line in a team game: says it to everyone ("Say ") or to the team ("TeamSay "). */
    private final Button teamSwitch;
    private static final String SAY = "Say ", TEAM_SAY = "TeamSay ";
    /** Keyboard closed by the player (Back) or by Enter: opened again by a tap. */
    private boolean dismissed;
    /** The keyboard asked by show() has not been on screen yet (Android may ignore the request:
     * another view or window has the typing at that moment): asked again at each poll. */
    private boolean awaited;
    /** Requests left for this opening. */
    private int tries;
    private static final int TRIES = 25;

    TextKeyboard(Context context) {
        super(context);
        imm = (InputMethodManager) context.getSystemService(Context.INPUT_METHOD_SERVICE);
        setFocusable(true);
        setFocusableInTouchMode(true);
        float density = context.getResources().getDisplayMetrics().density;
        barRow = new LinearLayout(context);
        barRow.setOrientation(LinearLayout.HORIZONTAL);
        int pad = Math.round(6 * density);
        barRow.setPadding(pad, pad, pad, pad);
        GradientDrawable bg = new GradientDrawable();
        bg.setColor(0xF0202020);
        bg.setCornerRadius(10 * density);
        barRow.setBackground(bg);
        barLine = new TextView(context);
        barLine.setTextColor(Color.WHITE);
        barLine.setTypeface(Typeface.MONOSPACE);
        barLine.setTextSize(15);
        barLine.setPadding(pad, 0, 2 * pad, 0);
        barLine.setGravity(android.view.Gravity.CENTER_VERTICAL);
        teamSwitch = new Button(context);
        teamSwitch.setAllCaps(false);
        teamSwitch.setTextSize(13);
        teamSwitch.setMinWidth(0);
        teamSwitch.setMinimumWidth(0);
        teamSwitch.setPadding(Math.round(10 * density), 0, Math.round(10 * density), 0);
        // The keyboard keeps the focus (a focused button would take the typing away).
        teamSwitch.setFocusable(false);
        teamSwitch.setOnClickListener(v -> switchTeam());
        teamSwitch.setVisibility(GONE);
        barRow.addView(teamSwitch);
        barRow.addView(barLine, new LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.MATCH_PARENT));
        bar = new HorizontalScrollView(context);
        bar.addView(barRow);
        bar.setVisibility(GONE);
    }

    /** The console's bar, laid by the activity over the top of the screen. */
    View bar() {
        return bar;
    }

    /** The game's field with the focus now: the open console first, then a menu text field. */
    private static int gameField() {
        try {
            if (NativeInput.consoleTyping()) return CONSOLE;
            return NativeInput.textField();
        } catch (UnsatisfiedLinkError e) {
            return 0;
        }
    }

    /** The text the game has in the field `f`. */
    private static String gameText(int f) {
        return f == CONSOLE ? NativeInput.consoleText() : NativeInput.textFieldText();
    }

    /** True while the keyboard is for the game's console. */
    boolean consoleOpen() {
        return field == CONSOLE;
    }

    /** Android Back over the console: its line dropped, the console and the keyboard closed. */
    void closeConsole() {
        NativeInput.closeConsole();
        dismissed = true;
        hide();
    }

    /** The All / Team switch: shown for a chat line ("Say " or "TeamSay ") in a team game. */
    private void updateTeamSwitch(String line) {
        boolean team = line.startsWith(TEAM_SAY);
        int kind;
        try {
            kind = NativeInput.multiplayer();
        } catch (UnsatisfiedLinkError e) {
            kind = 0;
        }
        boolean shown = kind == 2 && (team || line.startsWith(SAY));
        teamSwitch.setVisibility(shown ? VISIBLE : GONE);
        if (shown) teamSwitch.setText(team ? "To: Team  \u21C4" : "To: All  \u21C4");
    }

    /**
     * The switch tapped: the line said to the other side, what was typed kept. The game changes
     * its line itself (NativeInput.chatTeam): retyped through Backspaces and characters, the
     * line came out mixed, the two not reaching the console in the order sent.
     */
    private void switchTeam() {
        if (field != CONSOLE) return;
        String now = editable.toString();
        String next;
        if (now.startsWith(TEAM_SAY)) next = SAY + now.substring(TEAM_SAY.length());
        else if (now.startsWith(SAY)) next = TEAM_SAY + now.substring(SAY.length());
        else return;
        NativeInput.chatTeam(next.startsWith(TEAM_SAY));
        if (dismissed || !imeVisible()) {
            dismissed = false;
            show();
        }
        reset(next);
        barLine.setText("> " + next + "_");
        updateTeamSwitch(next);
        handler.removeCallbacks(check);
        handler.postDelayed(check, 300);
        imm.restartInput(this);
    }

    /** A recall button: its line replaces the console's, ready to be sent with Enter or edited. */
    private void recall(String line) {
        if (field != CONSOLE) return;
        // Keyboard closed by the player: back first (show() takes the game's line as it is).
        if (dismissed || !imeVisible()) {
            dismissed = false;
            show();
        }
        editable.clear();
        editable.append(line);
        Selection.setSelection(editable, editable.length());
        sync();
        barLine.setText("> " + line + "_");
        imm.restartInput(this);
    }

    /** The bar shows the game's line and a button per recent line. */
    private void updateBar() {
        String typed = NativeInput.consoleText();
        barLine.setText("> " + typed + "_");
        updateTeamSwitch(typed);
        String history = NativeInput.consoleHistory();
        if (history.equals(barHistory)) return;
        barHistory = history;
        // The team switch and the line stay; the recall buttons are made again.
        barRow.removeViews(2, barRow.getChildCount() - 2);
        if (history.isEmpty()) return;
        float density = getResources().getDisplayMetrics().density;
        for (String line : history.split("\n")) {
            Button b = new Button(getContext());
            b.setText(line);
            b.setAllCaps(false);
            b.setTextSize(13);
            b.setMinWidth(0);
            b.setMinimumWidth(0);
            b.setPadding(Math.round(10 * density), 0, Math.round(10 * density), 0);
            // The keyboard keeps the focus (a focused button would take the typing away).
            b.setFocusable(false);
            b.setOnClickListener(v -> recall(line));
            barRow.addView(b);
        }
    }

    /** Called regularly (UI thread): opens or closes the keyboard as the game's focus changes. */
    void poll() {
        int f = gameField();
        if (f == CONSOLE) updateBar();
        if (f == field) {
            if (f != 0) keepShown();
            return;
        }
        field = f;
        dismissed = false;
        if (f == 0) {
            hide();
        } else {
            show();
        }
    }

    /** The field is still open: the keyboard asked for and never seen is asked again; one that
     * was on screen and left (its own button) was closed by the player. */
    private void keepShown() {
        if (dismissed || android.os.Build.VERSION.SDK_INT < 30) return;
        if (imeVisible()) {
            if (awaited && tries < TRIES) android.util.Log.i("OpenXIII", "keyboard: on screen after " + (TRIES - tries + 1) + " requests");
            awaited = false;
        } else if (!awaited) {
            dismissed = true;
        } else if (tries > 0) {
            tries--;
            // Given the typing anew, as if it never had it.
            clearFocus();
            ask();
        }
    }

    /** The Chat button: the line opens, and its keyboard with it, whatever became of the line
     * opened before (still open with its keyboard closed, or sent a moment ago). */
    void openChat() {
        NativeInput.openConsole();
        if (field == CONSOLE) {
            dismissed = false;
            show();
        }
    }

    /** The console's line has its keyboard on screen (or is about to): no Chat button. */
    boolean consoleServed() {
        return field == CONSOLE && !dismissed;
    }

    /** A finger lifted on the screen: on the text field again, the keyboard comes back. */
    void onTap() {
        if (field == 0) return;
        final int f = field;
        handler.postDelayed(() -> {
            // Closed by Back, Enter or the keyboard's own button (which tells the app nothing).
            if (field == f && (dismissed || !imeVisible()) && gameField() == f) {
                dismissed = false;
                show();
            }
        }, 250);
    }

    /** Whether the keyboard is on screen (before Android 11: unknown, taken as closed). */
    private boolean imeVisible() {
        if (android.os.Build.VERSION.SDK_INT < 30) return false;
        android.view.WindowInsets insets = getRootWindowInsets();
        return insets != null && insets.isVisible(android.view.WindowInsets.Type.ime());
    }

    private void show() {
        reset(gameText(field));
        if (field == CONSOLE) {
            updateBar();
            bar.setVisibility(VISIBLE);
        }
        awaited = true;
        tries = TRIES;
        ask();
    }

    private void ask() {
        boolean focus = requestFocus();
        imm.restartInput(this);
        boolean taken = imm.showSoftInput(this, 0);
        if (!focus || !taken) {
            android.util.Log.i("OpenXIII", "keyboard: not given (focus " + focus + ", window " + hasWindowFocus() + ", active " + imm.isActive(this) + ")");
        }
    }

    private void hide() {
        handler.removeCallbacks(check);
        if (field != CONSOLE) bar.setVisibility(GONE);
        imm.hideSoftInputFromWindow(getWindowToken(), 0);
        clearFocus();
    }

    private void reset(String text) {
        editable.clear();
        editable.append(text);
        Selection.setSelection(editable, editable.length());
        sent = text;
    }

    /** Sends the difference between the keyboard's text and the game's: Backspaces, then characters. */
    private void sync() {
        if (field == 0) return;
        String now = editable.toString();
        int p = 0;
        while (p < now.length() && p < sent.length() && now.charAt(p) == sent.charAt(p)) p++;
        for (int i = sent.length(); i > p; i--) {
            NativeInput.key(0x08, true);
            NativeInput.key(0x08, false);
        }
        for (int i = p; i < now.length(); i++) NativeInput.character(now.charAt(i));
        sent = now;
        handler.removeCallbacks(check);
        handler.postDelayed(check, 200);
        // As an EditText does: the keyboard learns the new text and cursor once its edit is over.
        if (batch > 0) {
            reportPending = true;
        } else {
            reportExtracted();
        }
    }

    /** Keyboard's batch edits in progress (beginBatchEdit / endBatchEdit). */
    private int batch;
    private boolean reportPending;

    /** The game refused characters (not allowed, too long): the keyboard shows the game's text. */
    private final Runnable check = new Runnable() {
        @Override
        public void run() {
            if (field == 0 || gameField() != field) return;
            String game = gameText(field);
            if (!game.equals(sent)) {
                reset(game);
                if (monitoring) imm.updateExtractedText(TextKeyboard.this, extractToken, extracted());
                imm.restartInput(TextKeyboard.this);
            }
        }
    };

    /** The keyboard's own text box (landscape, extract mode) follows this one when it asked to. */
    private boolean monitoring;
    private int extractToken;

    /** The text for the keyboard's own text box: the field's text and its cursor. */
    private ExtractedText extracted() {
        ExtractedText t = new ExtractedText();
        t.text = editable;
        t.startOffset = 0;
        t.partialStartOffset = -1;
        t.partialEndOffset = -1;
        t.selectionStart = Selection.getSelectionStart(editable);
        t.selectionEnd = Selection.getSelectionEnd(editable);
        return t;
    }

    /** Text changed here, not by the keyboard (keys, game's text): its text box shows it. */
    private void reportExtracted() {
        if (monitoring) imm.updateExtractedText(this, extractToken, extracted());
        imm.updateSelection(this, Selection.getSelectionStart(editable), Selection.getSelectionEnd(editable),
                BaseInputConnection.getComposingSpanStart(editable), BaseInputConnection.getComposingSpanEnd(editable));
    }

    private void enter() {
        NativeInput.key(0x0D, true);
        NativeInput.key(0x0D, false);
        dismissed = true;
        hide();
    }

    @Override
    public boolean onCheckIsTextEditor() {
        return field != 0;
    }

    @Override
    public boolean onKeyPreIme(int keyCode, KeyEvent event) {
        // Back over the console closes it with the keyboard, and never reaches the game's menu.
        if (keyCode == KeyEvent.KEYCODE_BACK && field == CONSOLE) {
            if (event.getAction() == KeyEvent.ACTION_UP) closeConsole();
            return true;
        }
        // Back while the keyboard is open: Android closes it; the game stays in its menu.
        if (keyCode == KeyEvent.KEYCODE_BACK && event.getAction() == KeyEvent.ACTION_UP) dismissed = true;
        return super.onKeyPreIme(keyCode, event);
    }

    @Override
    public InputConnection onCreateInputConnection(EditorInfo out) {
        if (field == 0) return null;
        monitoring = false;
        batch = 0;
        reportPending = false;
        if (field == CONSOLE) {
            // Commands: no corrections nor capitals; the keyboard leaves the top of the screen
            // (the game and the console's bar) visible instead of its full-screen text box.
            out.inputType = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
                    | InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD;
            out.imeOptions = EditorInfo.IME_ACTION_GO | EditorInfo.IME_FLAG_NO_EXTRACT_UI
                    | EditorInfo.IME_FLAG_NO_FULLSCREEN;
        } else {
            out.inputType = InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
                    | ((field & 1) != 0 ? InputType.TYPE_TEXT_VARIATION_PASSWORD : 0);
            out.imeOptions = EditorInfo.IME_ACTION_DONE;
        }
        out.initialSelStart = editable.length();
        out.initialSelEnd = editable.length();
        return new Connection();
    }

    private final class Connection extends BaseInputConnection {
        Connection() {
            super(TextKeyboard.this, true);
        }

        @Override
        public Editable getEditable() {
            return editable;
        }

        /** Landscape: the keyboard's text box shows the field's text (empty without this). */
        @Override
        public ExtractedText getExtractedText(ExtractedTextRequest request, int flags) {
            if ((flags & InputConnection.GET_EXTRACTED_TEXT_MONITOR) != 0) {
                monitoring = true;
                extractToken = request != null ? request.token : 0;
            }
            return extracted();
        }

        @Override
        public boolean beginBatchEdit() {
            batch++;
            return super.beginBatchEdit();
        }

        @Override
        public boolean endBatchEdit() {
            boolean r = super.endBatchEdit();
            if (batch > 0) batch--;
            sync();
            if (batch == 0 && reportPending) {
                reportPending = false;
                reportExtracted();
            }
            return r;
        }

        @Override
        public boolean commitText(CharSequence text, int newCursorPosition) {
            boolean r = super.commitText(text, newCursorPosition);
            sync();
            return r;
        }

        @Override
        public boolean setComposingText(CharSequence text, int newCursorPosition) {
            boolean r = super.setComposingText(text, newCursorPosition);
            sync();
            return r;
        }

        @Override
        public boolean deleteSurroundingText(int before, int after) {
            boolean r = super.deleteSurroundingText(before, after);
            sync();
            return r;
        }

        @Override
        public boolean performEditorAction(int action) {
            enter();
            return true;
        }

        /** Keys sent by some keyboards instead of text. */
        @Override
        public boolean sendKeyEvent(KeyEvent e) {
            if (e.getAction() != KeyEvent.ACTION_DOWN) return true;
            int code = e.getKeyCode();
            if (code == KeyEvent.KEYCODE_ENTER || code == KeyEvent.KEYCODE_NUMPAD_ENTER) {
                enter();
            } else if (code == KeyEvent.KEYCODE_DEL) {
                int end = Selection.getSelectionEnd(editable);
                if (end > 0) {
                    editable.delete(end - 1, end);
                    sync();
                }
            } else {
                int u = e.getUnicodeChar();
                if (u > 0) {
                    int end = Math.max(0, Selection.getSelectionEnd(editable));
                    editable.insert(end, String.valueOf((char) u));
                    sync();
                }
            }
            return true;
        }
    }
}
