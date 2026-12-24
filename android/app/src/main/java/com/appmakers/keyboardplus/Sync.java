package com.appmakers.keyboardplus;

import android.content.ClipData;
import android.content.ClipDescription;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.SharedPreferences;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.net.Uri;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import com.appmakers.keyboardplus.sync.PairInfo;
import com.appmakers.keyboardplus.sync.SyncClient;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;

/**
 * Connects the system clipboard, the history and the paired PC. It lives as long
 * as the app's process, which Android keeps while this is the selected keyboard.
 */
final class Sync implements ClipboardManager.OnPrimaryClipChangedListener, SyncClient.Listener {
    private static Sync instance;

    private final Context context;
    private final ClipboardManager clipboard;
    private final Handler main = new Handler(Looper.getMainLooper());
    private SyncClient client;
    private PairInfo pair;
    /** Told when the history or the connection changes. */
    Runnable onChange;

    static Sync get(Context context) {
        if (instance == null) instance = new Sync(context.getApplicationContext());
        return instance;
    }

    private Sync(Context context) {
        this.context = context;
        clipboard = context.getSystemService(ClipboardManager.class);
        clipboard.addPrimaryClipChangedListener(this);
        pair = PairInfo.parse(Prefs.get(context).getString(Prefs.PAIRING, null));
        connect();
    }

    private void connect() {
        if (client != null) client.stop();
        client = null;
        if (pair == null) return;
        client = new SyncClient(pair, Build.MODEL, this);
        client.start();
    }

    /** Pairs with a scanned code, or unpairs with null. */
    void pair(PairInfo info) {
        pair = info;
        SharedPreferences.Editor edit = Prefs.get(context).edit();
        if (info == null) edit.remove(Prefs.PAIRING);
        else edit.putString(Prefs.PAIRING, info.uri);
        edit.apply();
        connect();
        changed();
    }

    String status() {
        if (pair == null) return "Not paired with a PC";
        boolean on = client != null && client.isConnected();
        return (on ? "Connected to " : "Looking for ") + pair.name;
    }

    boolean isConnected() {
        return client != null && client.isConnected();
    }

    boolean isPaired() {
        return pair != null;
    }

    void kick() {
        if (client != null && !client.isConnected()) client.kick();
    }

    /** Exchanges both histories. False if the PC is not connected. */
    boolean syncAll() {
        if (!isConnected()) return false;
        sendAll();
        client.askForEntries();
        return true;
    }

    /** Pins or unpins an entry here and on the PC. */
    void setPinned(ClipStore.Item item, boolean pinned) {
        ClipStore store = ClipStore.get(context);
        store.setPinned(item, pinned);
        if (client == null || !client.isConnected()) return;
        // A pinned entry goes too, in case the PC does not have it.
        if (pinned) sendEntry(store, item);
        sendPins();
    }

    private void sendPins() {
        byte[] records = ClipStore.get(context).pins();
        if (records != null && client != null && client.isConnected()) client.sendPins(records);
    }

    private void sendEntry(ClipStore store, ClipStore.Item item) {
        String text = item.text;
        File image = item.image == null ? null : store.imageFile(item);
        client.sendEntry(() -> image == null ? text.getBytes(StandardCharsets.UTF_8) : ClipStore.read(image),
                image != null, item.pinned, item.at);
    }

    /** Deletes a history entry here and on the PC. */
    void delete(ClipStore.Item item) {
        ClipStore store = ClipStore.get(context);
        // The clipboard must be read before the picture goes.
        forget(item);
        if (client != null) client.drop(item.image == null ? item.text : null);
        store.delete(item);
        sendDeletions();
    }

    /** Empties the clipboard if it still holds the entry, so that it stays deleted. */
    private void forget(ClipStore.Item item) {
        if (Build.VERSION.SDK_INT < 28) return;
        try {
            ClipData clip = clipboard.getPrimaryClip();
            if (clip == null || clip.getItemCount() == 0) return;
            ClipData.Item held = clip.getItemAt(0);
            boolean same = item.image != null
                    ? ClipProvider.uri(item.image).equals(held.getUri())
                    : held.getText() != null && item.text.equals(held.getText().toString().replace("\r\n", "\n"));
            if (same) clipboard.clearPrimaryClip();
        } catch (SecurityException ignored) {
            // Not ours to read just now.
        }
    }

    /** The whole record each time: it is small, and the PC may have missed some. */
    private void sendDeletions() {
        byte[] records = ClipStore.get(context).deletions();
        if (records != null && client != null && client.isConnected()) client.sendDeletions(records);
    }

    private void sendAll() {
        if (client == null) return;
        ClipStore store = ClipStore.get(context);
        for (ClipStore.Item item : store.items) sendEntry(store, item);
    }

    private void changed() {
        if (onChange != null) onChange.run();
    }

    @Override
    public void onPrimaryClipChanged() {
        ClipData clip;
        try {
            clip = clipboard.getPrimaryClip();
        } catch (SecurityException e) {
            return; // Only the selected keyboard may read it in the background.
        }
        if (clip == null || clip.getItemCount() == 0) return;
        ClipDescription description = clip.getDescription();
        // Password managers mark what must not be kept.
        if (description.getExtras() != null
                && description.getExtras().getBoolean("android.content.extra.IS_SENSITIVE")) {
            return;
        }
        ClipData.Item item = clip.getItemAt(0);
        Uri uri = item.getUri();
        if (uri != null && description.hasMimeType("image/*")) {
            // Ours came from the history or the PC already.
            if (!ClipProvider.AUTHORITY.equals(uri.getAuthority())) copyImage(uri);
            return;
        }
        CharSequence text = item.getText();
        if (text == null || text.length() == 0 || text.length() > ClipStore.MAX_TEXT) return;
        String value = text.toString().replace("\r\n", "\n");
        ClipStore store = ClipStore.get(context);
        store.revive(false, value.getBytes(StandardCharsets.UTF_8));
        // Writing what the PC sent comes back here; it is already at the top.
        if (!store.items.isEmpty() && value.equals(store.items.get(0).text)) return;
        store.addText(value);
        if (client != null) client.sendText(value);
        changed();
    }

    private void copyImage(Uri uri) {
        new Thread(() -> {
            byte[] png = readPng(uri);
            if (png == null) return;
            main.post(() -> {
                ClipStore.get(context).revive(true, png);
                if (ClipStore.get(context).addImage(png) != null && client != null) client.sendImage(png);
                changed();
            });
        }).start();
    }

    private byte[] readPng(Uri uri) {
        try (InputStream in = context.getContentResolver().openInputStream(uri)) {
            Bitmap bitmap = BitmapFactory.decodeStream(in);
            if (bitmap == null) return null;
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            bitmap.compress(Bitmap.CompressFormat.PNG, 100, out);
            bitmap.recycle();
            return out.toByteArray();
        } catch (IOException | SecurityException | OutOfMemoryError e) {
            return null;
        }
    }

    // What follows arrives on the connection's thread.

    @Override
    public void onText(String text) {
        main.post(() -> {
            if (text.isEmpty() || text.length() > ClipStore.MAX_TEXT) return;
            ClipStore.get(context).revive(false, text.getBytes(StandardCharsets.UTF_8));
            ClipStore.get(context).addText(text);
            clipboard.setPrimaryClip(ClipData.newPlainText("Clipboard Plus", text));
            changed();
        });
    }

    @Override
    public void onImage(byte[] png) {
        main.post(() -> {
            ClipStore.get(context).revive(true, png);
            ClipStore.Item item = ClipStore.get(context).addImage(png);
            if (item == null) return;
            clipboard.setPrimaryClip(ClipData.newUri(context.getContentResolver(), "Clipboard Plus",
                    ClipProvider.uri(item.image)));
            changed();
        });
    }

    @Override
    public void onEntry(String text, byte[] png, boolean pinned, long at) {
        main.post(() -> {
            ClipStore.get(context).merge(text, png, pinned, at);
            changed();
        });
    }

    @Override
    public void onDeleted(byte[] records) {
        main.post(() -> {
            ClipStore store = ClipStore.get(context);
            for (ClipStore.Item item : store.deleteFor(records)) forget(item);
            changed();
        });
    }

    @Override
    public void onPins(byte[] records) {
        main.post(() -> {
            if (ClipStore.get(context).applyPins(records)) changed();
        });
    }

    @Override
    public void onSendAll() {
        main.post(this::sendAll);
    }

    @Override
    public void onConnection(boolean connected) {
        main.post(() -> {
            // Deletions and pins chosen while out of reach.
            if (connected) {
                sendDeletions();
                sendPins();
            }
            changed();
        });
    }
}
