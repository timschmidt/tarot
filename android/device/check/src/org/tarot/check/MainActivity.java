/*
 * SPDX-License-Identifier: Apache-2.0
 */

package org.tarot.check;

import android.app.Activity;
import android.content.Intent;
import android.media.AudioAttributes;
import android.media.AudioFormat;
import android.media.AudioTrack;
import android.os.Bundle;
import android.os.PowerManager;
import android.text.Editable;
import android.text.TextWatcher;
import android.util.Log;
import android.view.Gravity;
import android.widget.EditText;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;

/**
 * A text field that fills the window. What happens to the app is written to
 * files/state.json and the text to files/text, which the test reads outside
 * Android. {@code am start} with the extras "awake" and "tone" (booleans) holds a
 * wake lock and plays a 440 Hz tone.
 */
public class MainActivity extends Activity {
    private static final String TAG = "TarotCheck";
    private static final int RATE = 48000;

    private final JSONObject mState = new JSONObject();
    private PowerManager.WakeLock mWakeLock;
    private AudioTrack mTone;
    private int mBacks;

    @Override
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        mWakeLock = getSystemService(PowerManager.class)
                .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "tarot:check");
        if (saved != null) mBacks = saved.getInt("backs");
        final EditText field = new EditText(this);
        field.setGravity(Gravity.TOP);
        final File text = new File(getFilesDir(), "text");
        try {
            field.setText(new String(Files.readAllBytes(text.toPath()), StandardCharsets.UTF_8));
            field.setSelection(field.length());
        } catch (IOException e) {
            Log.i(TAG, "Nothing typed yet");
        }
        field.addTextChangedListener(new TextWatcher() {
            @Override
            public void beforeTextChanged(CharSequence s, int start, int count, int after) {}

            @Override
            public void onTextChanged(CharSequence s, int start, int before, int count) {}

            @Override
            public void afterTextChanged(Editable s) {
                write("text", s.toString());
            }
        });
        field.addOnLayoutChangeListener((v, left, top, right, bottom, l, t, r, b) -> {
            record("width", right - left);
            record("height", bottom - top);
        });
        setContentView(field);
        field.requestFocus();
        record("backs", mBacks);
        obey(getIntent());
    }

    @Override
    protected void onSaveInstanceState(Bundle state) {
        super.onSaveInstanceState(state);
        state.putInt("backs", mBacks);
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        obey(intent);
    }

    @Override
    public void onBackPressed() {
        record("backs", ++mBacks);
    }

    @Override
    protected void onDestroy() {
        super.onDestroy();
        awake(false);
        tone(false);
    }

    private void obey(Intent intent) {
        if (intent.hasExtra("awake")) awake(intent.getBooleanExtra("awake", false));
        if (intent.hasExtra("tone")) tone(intent.getBooleanExtra("tone", false));
    }

    private void awake(boolean on) {
        if (on == mWakeLock.isHeld()) return;
        if (on) {
            mWakeLock.acquire();
        } else {
            mWakeLock.release();
        }
    }

    private void tone(boolean on) {
        if (mTone != null) {
            mTone.release();
            mTone = null;
        }
        if (!on) return;
        // One second holds a whole number of waves, so it repeats without a click.
        final short[] wave = new short[RATE];
        for (int i = 0; i < wave.length; i++) {
            wave[i] = (short) (8000 * Math.sin(2 * Math.PI * 440 * i / RATE));
        }
        mTone = new AudioTrack.Builder()
                .setAudioAttributes(new AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_MEDIA).build())
                .setAudioFormat(new AudioFormat.Builder()
                        .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                        .setSampleRate(RATE)
                        .setChannelMask(AudioFormat.CHANNEL_OUT_MONO).build())
                .setTransferMode(AudioTrack.MODE_STATIC)
                .setBufferSizeInBytes(wave.length * 2)
                .build();
        mTone.write(wave, 0, wave.length);
        mTone.setLoopPoints(0, wave.length, -1);
        mTone.play();
    }

    private void record(String name, int value) {
        try {
            mState.put(name, value);
        } catch (JSONException e) {
            throw new IllegalStateException(e);
        }
        write("state.json", mState.toString());
    }

    /** Replace the file at once, because the test may be reading it. */
    private void write(String name, String contents) {
        final File file = new File(getFilesDir(), name);
        final File next = new File(getFilesDir(), name + ".new");
        try (FileOutputStream out = new FileOutputStream(next)) {
            out.write(contents.getBytes(StandardCharsets.UTF_8));
        } catch (IOException e) {
            throw new IllegalStateException(e);
        }
        if (!next.renameTo(file)) throw new IllegalStateException("Cannot write " + file);
    }
}
