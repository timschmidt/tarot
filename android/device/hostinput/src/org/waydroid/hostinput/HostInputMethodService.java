/*
 * Copyright (C) 2026 The Waydroid Project
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *      http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

package org.waydroid.hostinput;

import android.content.Context;
import android.graphics.Matrix;
import android.graphics.PixelFormat;
import android.hardware.display.DisplayManager;
import android.inputmethodservice.InputMethodService;
import android.os.Binder;
import android.os.Handler;
import android.os.Looper;
import android.os.RemoteException;
import android.os.SystemProperties;
import android.text.InputType;
import android.util.Log;
import android.view.Display;
import android.view.Gravity;
import android.view.InsetsFrameProvider;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.view.inputmethod.CursorAnchorInfo;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.widget.FrameLayout;

import java.nio.charset.StandardCharsets;
import java.util.NoSuchElementException;

import vendor.waydroid.window.V1_3.IWaydroidInsetsCallback;
import vendor.waydroid.window.V1_3.IWaydroidTextInputCallback;
import vendor.waydroid.window.V1_3.IWaydroidWindow;
import vendor.waydroid.window.V1_3.TextInputState;

/**
 * An input method that draws no keys. The focused field is handed to the
 * host through the composer (IWaydroidWindow@1.3, zwp_text_input_v3); the
 * host's keyboard edits it. Its only view is an empty strip as tall as the
 * host's keyboard, so apps make room for that keyboard as for any other.
 */
public class HostInputMethodService extends InputMethodService {
    private static final String TAG = "WaydroidHostInput";

    // zwp_text_input_v3 content_hint
    private static final int HINT_COMPLETION = 0x1;
    private static final int HINT_SPELLCHECK = 0x2;
    private static final int HINT_AUTO_CAPITALIZATION = 0x4;
    private static final int HINT_UPPERCASE = 0x10;
    private static final int HINT_TITLECASE = 0x20;
    private static final int HINT_HIDDEN_TEXT = 0x40;
    private static final int HINT_SENSITIVE_DATA = 0x80;
    private static final int HINT_MULTILINE = 0x200;
    // zwp_text_input_v3 content_purpose
    private static final int PURPOSE_NORMAL = 0;
    private static final int PURPOSE_DIGITS = 2;
    private static final int PURPOSE_NUMBER = 3;
    private static final int PURPOSE_PHONE = 4;
    private static final int PURPOSE_URL = 5;
    private static final int PURPOSE_EMAIL = 6;
    private static final int PURPOSE_NAME = 7;
    private static final int PURPOSE_PASSWORD = 8;
    private static final int PURPOSE_PIN = 9;
    private static final int PURPOSE_DATE = 10;
    private static final int PURPOSE_TIME = 11;
    private static final int PURPOSE_DATETIME = 12;
    private static final int PURPOSE_TERMINAL = 13;

    // The protocol allows at most 4000 bytes of surrounding text.
    private static final int SURROUNDING_BYTES = 3800;
    private static final int SURROUNDING_CHARS = 1000;

    private final Handler mHandler = new Handler(Looper.getMainLooper());
    private IWaydroidWindow mWindow;
    private View mSpace;
    private int mInset;
    private boolean mShown;
    private boolean mComposing;
    private EditorInfo mEditor;
    // The text around the cursor as last sent to the host.
    private String mBefore = "";
    private String mAfter = "";
    private int mCursorX, mCursorY, mCursorWidth, mCursorHeight;

    // The host's own bottom band (a notification well), outside text input.
    private final Binder mBandOwner = new Binder();
    private View mBand;
    private WindowManager.LayoutParams mBandParams;
    private WindowManager mBandManager;

    private final IWaydroidInsetsCallback.Stub mInsetsCallback = new IWaydroidInsetsCallback.Stub() {
        @Override
        public void bottomInset(int height) {
            mHandler.post(() -> setBand(height));
        }
    };

    private final IWaydroidTextInputCallback.Stub mCallback = new IWaydroidTextInputCallback.Stub() {
        @Override
        public void done(int deleteBefore, int deleteAfter, String commit, String preedit,
                         int preeditCursorBegin, int preeditCursorEnd) {
            mHandler.post(() -> apply(deleteBefore, deleteAfter, commit, preedit));
        }

        @Override
        public void left() {
            // The host's focus moved to another window; the field keeps
            // Android's focus and the host's keyboard returns with it.
        }

        @Override
        public void keyboardInset(int height) {
            mHandler.post(() -> setInset(height));
        }
    };

    private IWaydroidWindow window() {
        if (mWindow == null) {
            try {
                mWindow = IWaydroidWindow.getService(false /* retry */);
            } catch (RemoteException | NoSuchElementException e) {
                Log.w(TAG, "composer text input unavailable: " + e);
            }
        }
        return mWindow;
    }

    @Override
    public void onCreate() {
        super.onCreate();
        if (!SystemProperties.getBoolean("persist.waydroid.host_insets", false))
            return;
        IWaydroidWindow window = window();
        if (window == null)
            return;
        try {
            window.setInsetsCallback(mInsetsCallback);
        } catch (RemoteException e) {
            mWindow = null;
            Log.w(TAG, "setInsetsCallback: " + e);
        }
    }

    @Override
    public void onDestroy() {
        IWaydroidWindow window = mWindow;
        if (window != null) {
            try {
                window.setInsetsCallback(null);
            } catch (RemoteException ignored) {
            }
        }
        setBand(0);
        super.onDestroy();
    }

    /**
     * An invisible, untouchable window at the bottom, as tall as the host's
     * band, providing a system overlay inset: apps fit above it as above a
     * navigation bar, but unlike one it is not part of the display
     * configuration, so nothing restarts.
     */
    private void setBand(int height) {
        Log.i(TAG, "host band " + height);
        if (height <= 0) {
            if (mBand != null) {
                mBandManager.removeView(mBand);
                mBand = null;
            }
            return;
        }
        if (mBand != null) {
            mBandParams.height = height;
            mBandManager.updateViewLayout(mBand, mBandParams);
            return;
        }
        Display display = getSystemService(DisplayManager.class).getDisplay(Display.DEFAULT_DISPLAY);
        Context context = createDisplayContext(display).createWindowContext(
                WindowManager.LayoutParams.TYPE_NAVIGATION_BAR_PANEL, null);
        mBandManager = context.getSystemService(WindowManager.class);
        mBandParams = new WindowManager.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, height,
                WindowManager.LayoutParams.TYPE_NAVIGATION_BAR_PANEL,
                WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE
                        | WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE
                        | WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN,
                PixelFormat.TRANSLUCENT);
        mBandParams.gravity = Gravity.BOTTOM;
        mBandParams.setTitle("WaydroidHostBand");
        mBandParams.providedInsets = new InsetsFrameProvider[] {
                new InsetsFrameProvider(mBandOwner, 0, WindowInsets.Type.systemOverlays())};
        mBand = new View(context);
        mBandManager.addView(mBand, mBandParams);
    }

    @Override
    public View onCreateInputView() {
        FrameLayout root = new FrameLayout(this);
        mSpace = new View(this);
        root.addView(mSpace, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, mInset));
        return root;
    }

    private void setInset(int height) {
        mInset = Math.max(0, height);
        if (mSpace != null) {
            ViewGroup.LayoutParams params = mSpace.getLayoutParams();
            params.height = mInset;
            mSpace.setLayoutParams(params);
        }
    }

    @Override
    public boolean onEvaluateInputViewShown() {
        // Waydroid reports a hardware keyboard; the host's keyboard is still wanted.
        return true;
    }

    @Override
    public boolean onEvaluateFullscreenMode() {
        return false;
    }

    @Override
    public void onComputeInsets(Insets outInsets) {
        super.onComputeInsets(outInsets);
        // The host's keyboard lies over this strip and takes its touches.
        outInsets.touchableInsets = Insets.TOUCHABLE_INSETS_REGION;
        outInsets.touchableRegion.setEmpty();
    }

    @Override
    public void onStartInputView(EditorInfo info, boolean restarting) {
        super.onStartInputView(info, restarting);
        mEditor = info;
        mShown = true;
        mComposing = false;
        mCursorWidth = mCursorHeight = 0;
        InputConnection ic = getCurrentInputConnection();
        if (ic != null)
            ic.requestCursorUpdates(InputConnection.CURSOR_UPDATE_IMMEDIATE
                    | InputConnection.CURSOR_UPDATE_MONITOR);
        IWaydroidWindow window = window();
        if (window == null)
            return;
        try {
            window.enableTextInput(describe(), mCallback);
        } catch (RemoteException e) {
            mWindow = null;
            Log.w(TAG, "enableTextInput: " + e);
        }
    }

    @Override
    public void onStartInput(EditorInfo info, boolean restarting) {
        super.onStartInput(info, restarting);
        // Focus can move to another field while the keyboard stays shown, with
        // no new onStartInputView: describe the new field to the host as well.
        if (!mShown || info == null || info.inputType == InputType.TYPE_NULL)
            return;
        mEditor = info;
        mComposing = false;
        mCursorWidth = mCursorHeight = 0;
        IWaydroidWindow window = window();
        if (window == null)
            return;
        try {
            window.enableTextInput(describe(), mCallback);
        } catch (RemoteException e) {
            mWindow = null;
        }
    }

    @Override
    public void onFinishInputView(boolean finishingInput) {
        super.onFinishInputView(finishingInput);
        mShown = false;
        IWaydroidWindow window = window();
        if (window == null)
            return;
        try {
            window.disableTextInput();
        } catch (RemoteException e) {
            mWindow = null;
        }
    }

    @Override
    public void onUpdateSelection(int oldSelStart, int oldSelEnd, int newSelStart, int newSelEnd,
                                  int candidatesStart, int candidatesEnd) {
        super.onUpdateSelection(oldSelStart, oldSelEnd, newSelStart, newSelEnd,
                candidatesStart, candidatesEnd);
        mComposing = candidatesStart >= 0 && candidatesEnd > candidatesStart;
        update();
    }

    @Override
    public void onUpdateCursorAnchorInfo(CursorAnchorInfo info) {
        float x = info.getInsertionMarkerHorizontal();
        float top = info.getInsertionMarkerTop();
        float bottom = info.getInsertionMarkerBottom();
        if (Float.isNaN(x) || Float.isNaN(top) || Float.isNaN(bottom))
            return;
        float[] points = {x, top, x, bottom};
        Matrix matrix = info.getMatrix();
        if (matrix != null)
            matrix.mapPoints(points);
        mCursorX = Math.round(points[0]);
        mCursorY = Math.round(points[1]);
        mCursorWidth = 1;
        mCursorHeight = Math.max(1, Math.round(points[3] - points[1]));
        update();
    }

    private void update() {
        if (!mShown)
            return;
        IWaydroidWindow window = window();
        if (window == null)
            return;
        try {
            window.updateTextInput(describe());
        } catch (RemoteException e) {
            mWindow = null;
        }
    }

    private boolean secure() {
        int type = mEditor == null ? 0 : mEditor.inputType;
        int variation = type & InputType.TYPE_MASK_VARIATION;
        switch (type & InputType.TYPE_MASK_CLASS) {
            case InputType.TYPE_CLASS_TEXT:
                return variation == InputType.TYPE_TEXT_VARIATION_PASSWORD
                        || variation == InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD
                        || variation == InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD;
            case InputType.TYPE_CLASS_NUMBER:
                return variation == InputType.TYPE_NUMBER_VARIATION_PASSWORD;
            default:
                return false;
        }
    }

    private TextInputState describe() {
        TextInputState state = new TextInputState();
        int type = mEditor == null ? 0 : mEditor.inputType;
        int variation = type & InputType.TYPE_MASK_VARIATION;
        int flags = type & InputType.TYPE_MASK_FLAGS;
        int hint = 0;
        int purpose = PURPOSE_NORMAL;
        switch (type & InputType.TYPE_MASK_CLASS) {
            case InputType.TYPE_CLASS_NUMBER:
                if (variation == InputType.TYPE_NUMBER_VARIATION_PASSWORD) {
                    purpose = PURPOSE_PIN;
                    hint |= HINT_HIDDEN_TEXT | HINT_SENSITIVE_DATA;
                } else if ((flags & (InputType.TYPE_NUMBER_FLAG_SIGNED
                        | InputType.TYPE_NUMBER_FLAG_DECIMAL)) != 0) {
                    purpose = PURPOSE_NUMBER;
                } else {
                    purpose = PURPOSE_DIGITS;
                }
                break;
            case InputType.TYPE_CLASS_PHONE:
                purpose = PURPOSE_PHONE;
                break;
            case InputType.TYPE_CLASS_DATETIME:
                purpose = variation == InputType.TYPE_DATETIME_VARIATION_DATE ? PURPOSE_DATE
                        : variation == InputType.TYPE_DATETIME_VARIATION_TIME ? PURPOSE_TIME
                        : PURPOSE_DATETIME;
                break;
            case InputType.TYPE_CLASS_TEXT:
                switch (variation) {
                    case InputType.TYPE_TEXT_VARIATION_PASSWORD:
                    case InputType.TYPE_TEXT_VARIATION_WEB_PASSWORD:
                        purpose = PURPOSE_PASSWORD;
                        hint |= HINT_HIDDEN_TEXT | HINT_SENSITIVE_DATA;
                        break;
                    case InputType.TYPE_TEXT_VARIATION_VISIBLE_PASSWORD:
                        purpose = PURPOSE_PASSWORD;
                        hint |= HINT_SENSITIVE_DATA;
                        break;
                    case InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS:
                    case InputType.TYPE_TEXT_VARIATION_WEB_EMAIL_ADDRESS:
                        purpose = PURPOSE_EMAIL;
                        break;
                    case InputType.TYPE_TEXT_VARIATION_URI:
                        purpose = PURPOSE_URL;
                        break;
                    case InputType.TYPE_TEXT_VARIATION_PERSON_NAME:
                        purpose = PURPOSE_NAME;
                        break;
                    default:
                        break;
                }
                if ((flags & InputType.TYPE_TEXT_FLAG_CAP_CHARACTERS) != 0)
                    hint |= HINT_UPPERCASE;
                else if ((flags & InputType.TYPE_TEXT_FLAG_CAP_WORDS) != 0)
                    hint |= HINT_TITLECASE;
                else if ((flags & InputType.TYPE_TEXT_FLAG_CAP_SENTENCES) != 0)
                    hint |= HINT_AUTO_CAPITALIZATION;
                if ((flags & InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS) == 0
                        && (hint & HINT_SENSITIVE_DATA) == 0)
                    hint |= HINT_COMPLETION | HINT_SPELLCHECK;
                if ((flags & (InputType.TYPE_TEXT_FLAG_MULTI_LINE
                        | InputType.TYPE_TEXT_FLAG_IME_MULTI_LINE)) != 0)
                    hint |= HINT_MULTILINE;
                break;
            default:
                // TYPE_NULL: the editor takes raw keys (terminals and the like).
                purpose = PURPOSE_TERMINAL;
                break;
        }
        state.contentHint = hint;
        state.contentPurpose = purpose;

        // Hidden text never leaves Android.
        String before = "", selected = "", after = "";
        InputConnection ic = getCurrentInputConnection();
        if (ic != null && !secure()) {
            before = text(ic.getTextBeforeCursor(SURROUNDING_CHARS, 0));
            selected = text(ic.getSelectedText(0));
            after = text(ic.getTextAfterCursor(SURROUNDING_CHARS, 0));
            if (bytes(selected) > SURROUNDING_BYTES / 2)
                selected = "";
            while (bytes(before) + bytes(selected) + bytes(after) > SURROUNDING_BYTES) {
                if (before.length() >= after.length() && !before.isEmpty())
                    before = before.substring(Math.min(before.length(), 64));
                else
                    after = after.substring(0, Math.max(0, after.length() - 64));
            }
        }
        mBefore = before;
        mAfter = after;
        // Lengths only, never the text: enough to follow edits in tests.
        Log.i(TAG, "surrounding " + before.length() + " " + selected.length() + " " + after.length());
        state.surroundingText = before + selected + after;
        state.anchor = bytes(before);
        state.cursor = bytes(before) + bytes(selected);
        state.cursorX = mCursorX;
        state.cursorY = mCursorY;
        state.cursorWidth = mCursorWidth;
        state.cursorHeight = mCursorHeight;
        return state;
    }

    private static String text(CharSequence text) {
        return text == null ? "" : text.toString();
    }

    private static int bytes(String text) {
        return text.getBytes(StandardCharsets.UTF_8).length;
    }

    /** UTF-16 units covering the last `count` UTF-8 bytes of `text`, or -1. */
    private static int charsFromEnd(String text, int count) {
        int end = text.length(), used = 0;
        while (used < count && end > 0) {
            int start = text.offsetByCodePoints(end, -1);
            used += bytes(text.substring(start, end));
            end = start;
        }
        return used >= count ? text.length() - end : -1;
    }

    /** UTF-16 units covering the first `count` UTF-8 bytes of `text`, or -1. */
    private static int charsFromStart(String text, int count) {
        int start = 0, used = 0;
        while (used < count && start < text.length()) {
            int end = text.offsetByCodePoints(start, 1);
            used += bytes(text.substring(start, end));
            start = end;
        }
        return used >= count ? start : -1;
    }

    private void apply(int deleteBefore, int deleteAfter, String commit, String preedit) {
        InputConnection ic = getCurrentInputConnection();
        if (ic == null || !mShown)
            return;
        ic.beginBatchEdit();
        if (deleteBefore > 0) {
            int chars = charsFromEnd(mBefore, deleteBefore);
            if (chars > 0)
                ic.deleteSurroundingText(chars, 0);
            else
                // Text Android did not share (hidden fields): delete by key.
                sendDownUpKeyEvents(KeyEvent.KEYCODE_DEL);
        }
        if (deleteAfter > 0) {
            int chars = charsFromStart(mAfter, deleteAfter);
            if (chars > 0)
                ic.deleteSurroundingText(0, chars);
            else
                sendDownUpKeyEvents(KeyEvent.KEYCODE_FORWARD_DEL);
        }
        if (!commit.isEmpty()) {
            boolean multiline = mEditor != null && (mEditor.inputType
                    & (InputType.TYPE_TEXT_FLAG_MULTI_LINE | InputType.TYPE_TEXT_FLAG_IME_MULTI_LINE)) != 0;
            if (commit.equals("\n") && !multiline) {
                // Enter in a one-line field runs its action (search, go, send).
                if (!sendDefaultEditorAction(true))
                    sendDownUpKeyEvents(KeyEvent.KEYCODE_ENTER);
            } else {
                ic.commitText(commit, 1);
            }
            mComposing = false;
        }
        if (!preedit.isEmpty()) {
            ic.setComposingText(preedit, 1);
            mComposing = true;
        } else if (mComposing) {
            ic.setComposingText("", 1);
            ic.finishComposingText();
            mComposing = false;
        }
        ic.endBatchEdit();
    }
}
