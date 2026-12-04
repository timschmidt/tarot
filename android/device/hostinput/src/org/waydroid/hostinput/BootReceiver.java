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

import android.content.BroadcastReceiver;
import android.content.ComponentName;
import android.content.ContentResolver;
import android.content.Context;
import android.content.Intent;
import android.os.SystemProperties;
import android.provider.Settings;
import android.util.Log;

/**
 * With persist.waydroid.host_keyboard set, the host keyboard is Android's only
 * enabled input method and its default, and is used even though Waydroid
 * reports a hardware keyboard.
 */
public class BootReceiver extends BroadcastReceiver {
    private static final String TAG = "WaydroidHostInput";

    @Override
    public void onReceive(Context context, Intent intent) {
        if (!SystemProperties.getBoolean("persist.waydroid.host_keyboard", false))
            return;
        String id = new ComponentName(context, HostInputMethodService.class).flattenToShortString();
        ContentResolver resolver = context.getContentResolver();
        Settings.Secure.putString(resolver, Settings.Secure.ENABLED_INPUT_METHODS, id);
        Settings.Secure.putString(resolver, Settings.Secure.DEFAULT_INPUT_METHOD, id);
        Settings.Secure.putInt(resolver, "show_ime_with_hard_keyboard", 1);
        Log.i(TAG, "host keyboard is the only input method: " + id);
    }
}
