package com.appmakers.keyboardplus.core;

import java.nio.ByteBuffer;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.ArrayList;
import java.util.Iterator;
import java.util.List;

/** What was deleted and when, so that another device's copy goes too. */
public final class Deleted {
    /** Deletions beyond this are forgotten, oldest first. */
    public static final int MAX = 200;
    /** A digest and, on the wire, an age. */
    private static final int RECORD = 40;

    private static final class Entry {
        final byte[] digest;
        final long at;

        Entry(byte[] digest, long at) {
            this.digest = digest;
            this.at = at;
        }
    }

    /** Oldest first. */
    private final List<Entry> entries = new ArrayList<>();

    /** Names an entry by its frame type and content, as docs/sync.md has it. */
    public static byte[] digest(boolean image, byte[] content) {
        try {
            MessageDigest sha = MessageDigest.getInstance("SHA-256");
            sha.update((byte) (image ? 3 : 2));
            return sha.digest(content);
        } catch (NoSuchAlgorithmException e) {
            throw new IllegalStateException(e); // Every Android has it.
        }
    }

    public boolean isEmpty() {
        return entries.isEmpty();
    }

    public void add(byte[] digest, long at) {
        for (Entry old : entries) {
            if (MessageDigest.isEqual(old.digest, digest)) at = Math.max(at, old.at);
        }
        remove(digest);
        int place = entries.size();
        while (place > 0 && entries.get(place - 1).at > at) place--;
        entries.add(place, new Entry(digest, at));
        if (entries.size() > MAX) entries.remove(0);
    }

    /** Forgets a deletion, because the thing was copied again. True if there was one. */
    public boolean remove(byte[] digest) {
        boolean found = false;
        for (Iterator<Entry> all = entries.iterator(); all.hasNext();) {
            if (MessageDigest.isEqual(all.next().digest, digest)) {
                all.remove();
                found = true;
            }
        }
        return found;
    }

    /** Whether an entry copied at {@code at} has been deleted since. */
    public boolean covers(byte[] digest, long at) {
        for (Entry entry : entries) {
            if (at <= entry.at && MessageDigest.isEqual(entry.digest, digest)) return true;
        }
        return false;
    }

    /** Records as the wire has them: each digest with its age at {@code now}. */
    public byte[] encode(long now) {
        ByteBuffer out = ByteBuffer.allocate(entries.size() * RECORD);
        for (Entry entry : entries) out.put(entry.digest).putLong(Math.max(0, now - entry.at));
        return out.array();
    }

    /** Adds records that arrived, or were saved, as {@link #encode} wrote them at {@code now}. */
    public void decode(byte[] records, long now) {
        ByteBuffer in = ByteBuffer.wrap(records);
        while (in.remaining() >= RECORD) {
            byte[] digest = new byte[32];
            in.get(digest);
            add(digest, now - Math.max(0, in.getLong()));
        }
    }
}
