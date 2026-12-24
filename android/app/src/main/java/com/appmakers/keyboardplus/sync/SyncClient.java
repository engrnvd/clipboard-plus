package com.appmakers.keyboardplus.sync;

import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.net.DatagramPacket;
import java.net.DatagramSocket;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.Socket;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.MessageDigest;
import java.security.SecureRandom;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.concurrent.LinkedBlockingDeque;
import java.util.concurrent.TimeUnit;
import java.util.function.Supplier;
import javax.crypto.Cipher;
import javax.crypto.Mac;
import javax.crypto.spec.GCMParameterSpec;
import javax.crypto.spec.SecretKeySpec;

/** Keeps a connection to the paired PC and exchanges copies with it. */
public final class SyncClient {
    public interface Listener {
        void onText(String text);
        void onImage(byte[] png);
        void onConnection(boolean connected);
        /** Part of the PC's history, which does not go on the clipboard. */
        void onEntry(String text, byte[] png, boolean pinned, long at);
        void onSendAll();
        /** Entries the PC deleted: a digest and an age for each. */
        void onDeleted(byte[] records);
        /** The PC's pin choices: a digest, flags and an age for each. */
        void onPins(byte[] records);
    }

    private static final int HELLO = 1, TEXT = 2, IMAGE = 3, PING = 4, ENTRY = 5, ASK = 6, DELETED = 7, PINS = 8;
    public static final int MAX_FRAME = 12 << 20;
    private static final int OUTBOX = 20;

    private final PairInfo pair;
    private final String deviceName;
    private final Listener listener;
    private final LinkedBlockingDeque<Supplier<byte[]>> outbox = new LinkedBlockingDeque<>();
    private final Object wake = new Object();
    private boolean kicked;
    private volatile boolean stopped;
    private volatile boolean connected;
    private volatile Socket socket;
    private String lastHost;

    public SyncClient(PairInfo pair, String deviceName, Listener listener) {
        this.pair = pair;
        this.deviceName = deviceName;
        this.listener = listener;
    }

    public void start() {
        Thread thread = new Thread(this::run, "sync");
        thread.setDaemon(true);
        thread.start();
    }

    public void stop() {
        stopped = true;
        close(socket);
        kick();
    }

    public boolean isConnected() {
        return connected;
    }

    /** Stops waiting and tries to connect now. */
    public void kick() {
        synchronized (wake) {
            kicked = true;
            wake.notifyAll();
        }
    }

    public void sendText(String text) {
        queue(TEXT, text.getBytes(StandardCharsets.UTF_8));
    }

    public void sendImage(byte[] png) {
        queue(IMAGE, png);
    }

    public void sendDeletions(byte[] records) {
        queue(DELETED, records);
    }

    public void sendPins(byte[] records) {
        queue(PINS, records);
    }

    /** Takes back a text still waiting to be sent, because it was deleted. */
    public void drop(String text) {
        if (text == null) return;
        byte[] body = text.getBytes(StandardCharsets.UTF_8);
        outbox.removeIf(waiting -> waiting instanceof Copy && ((Copy) waiting).holds(TEXT, body));
    }

    /** A frame for something just copied, as opposed to a history entry read later. */
    private static final class Copy implements Supplier<byte[]> {
        private final byte[] frame;

        Copy(byte[] frame) {
            this.frame = frame;
        }

        @Override
        public byte[] get() {
            return frame;
        }

        boolean holds(int type, byte[] body) {
            return frame[0] == type && Arrays.equals(Arrays.copyOfRange(frame, 1, frame.length), body);
        }
    }

    private void queue(int type, byte[] body) {
        if (body.length >= MAX_FRAME - 32) return;
        byte[] frame = new byte[body.length + 1];
        frame[0] = (byte) type;
        System.arraycopy(body, 0, frame, 1, body.length);
        // While out of reach, the oldest waiting copy makes way for a newer one.
        while (!connected && outbox.size() >= OUTBOX) outbox.pollFirst();
        outbox.offerLast(new Copy(frame));
        kick();
    }

    /** Queues a history entry. The body is read when its turn comes; null skips it. */
    public void sendEntry(Supplier<byte[]> body, boolean image, boolean pinned, long at) {
        outbox.offerLast(() -> {
            byte[] bytes = body.get();
            if (bytes == null || bytes.length >= MAX_FRAME - 48) return null;
            return ByteBuffer.allocate(bytes.length + 11).put((byte) ENTRY).put((byte) (pinned ? 1 : 0))
                    .put((byte) (image ? IMAGE : TEXT))// An age, not a time, so that the two clocks need not agree.
                    .putLong(Math.max(0, System.currentTimeMillis() - at)).put(bytes).array();
        });
        kick();
    }

    public void askForEntries() {
        outbox.offerLast(() -> new byte[] {ASK});
        kick();
    }

    private void run() {
        long pause = 2000;
        while (!stopped) {
            try {
                Socket open = connect();
                if (open != null) {
                    pause = 2000;
                    serve(open);
                }
            } catch (IOException | GeneralSecurityException ignored) {
                // Out of reach, or no longer paired: try again later.
            }
            synchronized (wake) {
                if (!kicked && !stopped) {
                    try {
                        wake.wait(pause);
                    } catch (InterruptedException e) {
                        return;
                    }
                }
                kicked = false;
            }
            pause = Math.min(pause * 2, 60_000);
        }
    }

    private Socket tryHost(String host) {
        Socket attempt = new Socket();
        try {
            attempt.connect(new InetSocketAddress(host, pair.port), 2500);
            lastHost = host;
            return attempt;
        } catch (IOException e) {
            close(attempt);
            return null;
        }
    }

    private Socket connect() throws IOException, GeneralSecurityException {
        List<String> hosts = new ArrayList<>(pair.hosts);
        if (lastHost != null) {
            hosts.remove(lastHost);
            hosts.add(0, lastHost);
        }
        for (String host : hosts) {
            Socket found = tryHost(host);
            if (found != null || stopped) return found;
        }
        String host = search();
        return host == null ? null : tryHost(host);
    }

    /** Asks the network where the PC is now. */
    private String search() throws IOException, GeneralSecurityException {
        byte[] digest = MessageDigest.getInstance("SHA-256").digest(pair.key);
        byte[] wanted = new byte[12];
        System.arraycopy("CBPD".getBytes(StandardCharsets.US_ASCII), 0, wanted, 0, 4);
        System.arraycopy(digest, 0, wanted, 4, 8);
        try (DatagramSocket udp = new DatagramSocket()) {
            udp.setBroadcast(true);
            udp.setSoTimeout(1500);
            udp.send(new DatagramPacket(wanted, wanted.length, InetAddress.getByName("255.255.255.255"), pair.port));
            DatagramPacket reply = new DatagramPacket(new byte[32], 32);
            udp.receive(reply);
            boolean ours = Arrays.equals(Arrays.copyOf(reply.getData(), reply.getLength()), wanted);
            return ours ? reply.getAddress().getHostAddress() : null;
        }
    }

    private static final class Direction {
        private final SecretKeySpec key;
        private final Cipher cipher;
        private long counter;

        Direction(byte[] shared, String label, byte[] phone, byte[] pc) throws GeneralSecurityException {
            Mac mac = Mac.getInstance("HmacSHA256");
            mac.init(new SecretKeySpec(shared, "HmacSHA256"));
            mac.update(label.getBytes(StandardCharsets.US_ASCII));
            mac.update(phone);
            mac.update(pc);
            key = new SecretKeySpec(mac.doFinal(), "AES");
            cipher = Cipher.getInstance("AES/GCM/NoPadding");
        }

        byte[] apply(int mode, byte[] data) throws GeneralSecurityException {
            byte[] nonce = ByteBuffer.allocate(12).putInt(0).putLong(counter++).array();
            cipher.init(mode, key, new GCMParameterSpec(128, nonce));
            return cipher.doFinal(data);
        }
    }

    private static void write(DataOutputStream out, Direction send, byte[] plain)
            throws IOException, GeneralSecurityException {
        byte[] sealed = send.apply(Cipher.ENCRYPT_MODE, plain);
        out.writeInt(sealed.length);
        out.write(sealed);
        out.flush();
    }

    private static byte[] read(DataInputStream in, Direction receive) throws IOException, GeneralSecurityException {
        int length = in.readInt();
        if (length < 16 || length > MAX_FRAME) throw new IOException("bad frame");
        byte[] sealed = new byte[length];
        in.readFully(sealed);
        return receive.apply(Cipher.DECRYPT_MODE, sealed);
    }

    private void serve(Socket open) throws IOException, GeneralSecurityException {
        socket = open;
        Thread writer = null;
        try {
            if (stopped) return;
            open.setSoTimeout(10_000);
            DataInputStream in = new DataInputStream(open.getInputStream());
            DataOutputStream out = new DataOutputStream(open.getOutputStream());
            byte[] mine = new byte[16];
            new SecureRandom().nextBytes(mine);
            out.write("CBP1".getBytes(StandardCharsets.US_ASCII));
            out.write(mine);
            out.flush();
            byte[] theirs = new byte[16];
            in.readFully(theirs);
            Direction send = new Direction(pair.key, "c2s", mine, theirs);
            Direction receive = new Direction(pair.key, "s2c", mine, theirs);
            byte[] name = deviceName.getBytes(StandardCharsets.UTF_8);
            byte[] hello = new byte[name.length + 1];
            hello[0] = HELLO;
            System.arraycopy(name, 0, hello, 1, name.length);
            write(out, send, hello);
            byte[] answer = read(in, receive);
            if (answer.length == 0 || answer[0] != HELLO) return;

            connected = true;
            listener.onConnection(true);
            writer = new Thread(() -> {
                try {
                    while (!open.isClosed()) {
                        Supplier<byte[]> next = outbox.pollFirst(45, TimeUnit.SECONDS);
                        if (open.isClosed()) {
                            if (next != null) outbox.offerFirst(next);
                            return;
                        }
                        byte[] frame = next == null ? null : next.get();
                        try {
                            write(out, send, frame != null ? frame : new byte[] {PING});
                        } catch (IOException e) {
                            // Keep it for the next connection.
                            if (next != null) outbox.offerFirst(next);
                            throw e;
                        }
                    }
                } catch (IOException | GeneralSecurityException | InterruptedException e) {
                    close(open);
                }
            }, "sync-send");
            writer.setDaemon(true);
            writer.start();

            // The PC answers each ping, so silence means the link is dead.
            open.setSoTimeout(100_000);
            while (!stopped) {
                byte[] frame = read(in, receive);
                if (frame.length == 0) continue;
                byte[] body = Arrays.copyOfRange(frame, 1, frame.length);
                if (frame[0] == TEXT) listener.onText(new String(body, StandardCharsets.UTF_8));
                else if (frame[0] == IMAGE) listener.onImage(body);
                else if (frame[0] == ASK) listener.onSendAll();
                else if (frame[0] == DELETED) listener.onDeleted(body);
                else if (frame[0] == PINS) listener.onPins(body);
                else if (frame[0] == ENTRY && body.length >= 10) entry(body);
            }
        } finally {
            close(open);
            if (writer != null) writer.interrupt();
            if (connected) {
                connected = false;
                listener.onConnection(false);
            }
        }
    }

    /** An entry is flags, kind, age and content. */
    private void entry(byte[] body) {
        boolean pinned = (body[0] & 1) != 0;
        long at = System.currentTimeMillis() - Math.max(0, ByteBuffer.wrap(body, 2, 8).getLong());
        byte[] content = Arrays.copyOfRange(body, 10, body.length);
        if (body[1] == TEXT) listener.onEntry(new String(content, StandardCharsets.UTF_8), null, pinned, at);
        else if (body[1] == IMAGE) listener.onEntry(null, content, pinned, at);
    }

    private static void close(Socket socket) {
        if (socket == null) return;
        try {
            socket.close();
        } catch (IOException ignored) {
            // Already unusable.
        }
    }
}
