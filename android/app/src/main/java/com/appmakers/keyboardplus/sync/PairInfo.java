package com.appmakers.keyboardplus.sync;

import java.net.InetAddress;
import java.net.UnknownHostException;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/** What the PC's QR code holds. See docs/sync.md. */
public final class PairInfo {
    public final String uri;
    public final byte[] key;
    public final int port;
    public final List<String> hosts;
    public final String name;

    private PairInfo(String uri, byte[] key, int port, List<String> hosts, String name) {
        this.uri = uri;
        this.key = key;
        this.port = port;
        this.hosts = hosts;
        this.name = name;
    }

    /** Null if this is not a pairing code. Only local network addresses are accepted. */
    public static PairInfo parse(String uri) {
        String prefix = "keyboardplus://pair?";
        if (uri == null || !uri.startsWith(prefix)) return null;
        Map<String, String> values = new HashMap<>();
        for (String pair : uri.substring(prefix.length()).split("&")) {
            int equals = pair.indexOf('=');
            if (equals > 0) values.put(pair.substring(0, equals), pair.substring(equals + 1));
        }
        String hex = values.get("key");
        if (!"1".equals(values.get("v")) || hex == null || !hex.matches("[0-9a-f]{64}")) return null;
        byte[] key = new byte[32];
        for (int i = 0; i < 32; i++) key[i] = (byte) Integer.parseInt(hex.substring(i * 2, i * 2 + 2), 16);
        int port;
        try {
            port = Integer.parseInt(values.get("port"));
        } catch (NumberFormatException e) {
            return null;
        }
        List<String> hosts = new ArrayList<>();
        for (String host : String.valueOf(values.get("hosts")).split(",")) {
            if (isLocal(host)) hosts.add(host);
        }
        if (port < 1 || port > 65535 || hosts.isEmpty()) return null;
        String name = values.get("name");
        return new PairInfo(uri, key, port, hosts, name == null || name.isEmpty() ? "PC" : name);
    }

    static boolean isLocal(String host) {
        if (!host.matches("\\d{1,3}(\\.\\d{1,3}){3}")) return false;
        try {
            InetAddress address = InetAddress.getByName(host);
            return address.isSiteLocalAddress() || address.isLoopbackAddress() || address.isLinkLocalAddress();
        } catch (UnknownHostException e) {
            return false;
        }
    }
}
