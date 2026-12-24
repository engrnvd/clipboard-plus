package com.appmakers.keyboardplus;

import android.content.Context;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.ArrayList;
import java.util.List;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/** Clipboard history: newest first, up to 20 unpinned items. Images live in files. */
final class ClipStore {
    static final int MAX_RECENT = 20;
    static final int MAX_TEXT = 1 << 20;
    static final int MAX_IMAGE_BYTES = 10 << 20;

    static final class Item {
        final String text;
        /** The image's file name, or null for text. */
        final String image;
        boolean pinned;

        Item(String text, String image, boolean pinned) {
            this.text = text;
            this.image = image;
            this.pinned = pinned;
        }
    }

    private static ClipStore instance;
    private final File file;
    private final File images;
    final List<Item> items = new ArrayList<>();

    /** Shared by the keyboard and the settings screens. Use on the main thread. */
    static ClipStore get(Context context) {
        if (instance == null) instance = new ClipStore(context.getApplicationContext().getFilesDir());
        return instance;
    }

    private ClipStore(File dir) {
        file = new File(dir, "clips.json");
        images = new File(dir, "images");
        try {
            JSONArray saved = new JSONArray(new String(readAll(file), StandardCharsets.UTF_8));
            for (int i = 0; i < saved.length(); i++) {
                JSONObject o = saved.getJSONObject(i);
                items.add(new Item(o.optString("text"), o.has("image") ? o.getString("image") : null,
                        o.optBoolean("pinned")));
            }
        } catch (IOException | JSONException ignored) {
            // No history yet.
        }
    }

    private static byte[] readAll(File file) throws IOException {
        try (InputStream in = new FileInputStream(file)) {
            byte[] bytes = new byte[(int) file.length()];
            int at = 0;
            while (at < bytes.length) {
                int read = in.read(bytes, at, bytes.length - at);
                if (read < 0) break;
                at += read;
            }
            return bytes;
        }
    }

    File imageFile(Item item) {
        return new File(images, item.image);
    }

    private void add(Item item) {
        for (int i = 0; i < items.size(); i++) {
            Item old = items.get(i);
            boolean same = item.image == null ? old.image == null && old.text.equals(item.text)
                    : item.image.equals(old.image);
            if (same) {
                // Copied again: bring it to the top, still pinned if it was.
                item.pinned = old.pinned;
                items.remove(i);
                break;
            }
        }
        items.add(0, item);
        int recent = 0;
        for (int i = 0; i < items.size(); i++) {
            if (!items.get(i).pinned && ++recent > MAX_RECENT) remove(i--);
        }
        save();
    }

    void addText(String text) {
        if (!text.isEmpty() && text.length() <= MAX_TEXT) add(new Item(text, null, false));
    }

    /** Stores PNG bytes. Returns the item, or null if it could not be kept. */
    Item addImage(byte[] png) {
        if (png.length > MAX_IMAGE_BYTES) return null;
        try {
            byte[] digest = MessageDigest.getInstance("SHA-256").digest(png);
            StringBuilder name = new StringBuilder();
            for (int i = 0; i < 8; i++) name.append(String.format("%02x", digest[i]));
            Item item = new Item("", name.append(".png").toString(), false);
            images.mkdirs();
            try (FileOutputStream out = new FileOutputStream(imageFile(item))) {
                out.write(png);
            }
            add(item);
            return item;
        } catch (IOException | NoSuchAlgorithmException e) {
            return null;
        }
    }

    void remove(int index) {
        Item item = items.remove(index);
        if (item.image != null) imageFile(item).delete();
    }

    void save() {
        JSONArray array = new JSONArray();
        try {
            for (Item item : items) {
                JSONObject o = new JSONObject().put("text", item.text).put("pinned", item.pinned);
                if (item.image != null) o.put("image", item.image);
                array.put(o);
            }
            File temporary = new File(file.getPath() + ".tmp");
            try (FileOutputStream out = new FileOutputStream(temporary)) {
                out.write(array.toString().getBytes(StandardCharsets.UTF_8));
            }
            temporary.renameTo(file);
        } catch (IOException | JSONException ignored) {
            // Tried again at the next change.
        }
    }
}
