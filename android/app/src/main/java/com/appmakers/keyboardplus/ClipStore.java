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
        /** When it was copied, to order entries from two devices. */
        long at;

        Item(String text, String image, boolean pinned) {
            this(text, image, pinned, System.currentTimeMillis());
        }

        Item(String text, String image, boolean pinned, long at) {
            this.text = text;
            this.image = image;
            this.pinned = pinned;
            this.at = at;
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
                // Older histories have no times; go by the file's age.
                items.add(new Item(o.optString("text"), o.has("image") ? o.getString("image") : null,
                        o.optBoolean("pinned"), o.optLong("at", file.lastModified() - i * 1000L)));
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

    static byte[] read(File file) {
        try {
            return readAll(file);
        } catch (IOException e) {
            return null;
        }
    }

    File imageFile(Item item) {
        return new File(images, item.image);
    }

    private int find(Item item) {
        for (int i = 0; i < items.size(); i++) {
            Item old = items.get(i);
            if (item.image == null ? old.image == null && old.text.equals(item.text) : item.image.equals(old.image)) {
                return i;
            }
        }
        return -1;
    }

    private void add(Item item) {
        int old = find(item);
        if (old >= 0) {
            // Copied again: bring it to the top, still pinned if it was.
            item.pinned = items.remove(old).pinned;
        }
        items.add(0, item);
        trim();
        save();
    }

    private void trim() {
        int recent = 0;
        for (int i = 0; i < items.size(); i++) {
            if (!items.get(i).pinned && ++recent > MAX_RECENT) remove(i--);
        }
    }

    /** Takes in one of the PC's entries, in its place by time. */
    void merge(String text, byte[] png, boolean pinned, long at) {
        String name = "";
        if (png == null) {
            if (text.isEmpty() || text.length() > MAX_TEXT) return;
        } else {
            name = png.length > MAX_IMAGE_BYTES ? null : imageName(png);
            if (name == null) return;
        }
        Item item = new Item(png == null ? text : "", png == null ? null : name, pinned, at);
        int old = find(item);
        if (old >= 0) {
            items.get(old).pinned |= pinned;
        } else {
            int place = 0;
            while (place < items.size() && items.get(place).at >= at) place++;
            // Store the picture first: trimming deletes it again if it is too old.
            if (png != null && !write(item, png)) return;
            items.add(place, item);
            trim();
        }
        save();
    }

    private static String imageName(byte[] png) {
        try {
            byte[] digest = MessageDigest.getInstance("SHA-256").digest(png);
            StringBuilder name = new StringBuilder();
            for (int i = 0; i < 8; i++) name.append(String.format("%02x", digest[i]));
            return name.append(".png").toString();
        } catch (NoSuchAlgorithmException e) {
            return null;
        }
    }

    private boolean write(Item item, byte[] png) {
        images.mkdirs();
        try (FileOutputStream out = new FileOutputStream(imageFile(item))) {
            out.write(png);
            return true;
        } catch (IOException e) {
            return false;
        }
    }

    void addText(String text) {
        if (!text.isEmpty() && text.length() <= MAX_TEXT) add(new Item(text, null, false));
    }

    /** Stores PNG bytes. Returns the item, or null if it could not be kept. */
    Item addImage(byte[] png) {
        String name = png.length > MAX_IMAGE_BYTES ? null : imageName(png);
        if (name == null) return null;
        Item item = new Item("", name, false);
        if (!write(item, png)) return null;
        add(item);
        return item;
    }

    void remove(int index) {
        Item item = items.remove(index);
        if (item.image != null) imageFile(item).delete();
    }

    void save() {
        JSONArray array = new JSONArray();
        try {
            for (Item item : items) {
                JSONObject o = new JSONObject().put("text", item.text).put("pinned", item.pinned)
                        .put("at", item.at);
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
