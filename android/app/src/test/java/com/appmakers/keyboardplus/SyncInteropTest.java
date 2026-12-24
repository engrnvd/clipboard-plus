package com.appmakers.keyboardplus;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assume.assumeNotNull;

import com.appmakers.keyboardplus.sync.PairInfo;
import com.appmakers.keyboardplus.sync.SyncClient;
import java.nio.file.Files;
import java.nio.file.Paths;
import java.util.concurrent.LinkedBlockingQueue;
import java.util.concurrent.TimeUnit;
import org.junit.Test;

public class SyncInteropTest {
    @Test
    public void talksToThePcApp() throws Exception {
        String file = System.getenv("SYNC_PAIR");
        assumeNotNull(file);
        PairInfo pair = PairInfo.parse(new String(Files.readAllBytes(Paths.get(file)), "UTF-8").trim());
        assertNotNull(pair);
        LinkedBlockingQueue<Object> received = new LinkedBlockingQueue<>();
        SyncClient client = new SyncClient(pair, "Test phone", new SyncClient.Listener() {
            public void onText(String text) {
                received.add(text);
            }

            public void onImage(byte[] png) {
                received.add(png);
            }

            public void onConnection(boolean connected) {
                received.add(connected);
            }

            public void onEntry(String text, byte[] png, boolean pinned, long at) {}

            public void onSendAll() {}

            public void onDeleted(byte[] records) {}

            public void onPins(byte[] records) {}
        });
        client.start();
        assertEquals(true, received.poll(15, TimeUnit.SECONDS));
        client.sendText("from the phone\nsecond line \u2713");
        // The script driving the PC answers by copying this.
        assertEquals("from the PC\nsecond line", received.poll(30, TimeUnit.SECONDS));
        Object image = received.poll(30, TimeUnit.SECONDS);
        assertEquals(0x89, ((byte[]) image)[0] & 0xff);
        client.sendImage((byte[]) image);
        Thread.sleep(1000);
        client.stop();
    }
}
