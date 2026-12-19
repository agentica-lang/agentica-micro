package com.agenticalang.micro;

import java.io.InputStream;
import java.net.InetSocketAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.KeyStore;
import java.util.Arrays;
import java.util.concurrent.TimeUnit;
import javax.net.ssl.KeyManagerFactory;
import javax.net.ssl.SSLContext;
import javax.net.ssl.SSLServerSocket;
import javax.net.ssl.SSLSocket;
import javax.net.ssl.TrustManagerFactory;

public final class TcpCheck {
    private static int awaitExchange(String operation, Sockets net, int op, long id, long arg,
            ByteBuffer in, ByteBuffer out) {
        long deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(10);
        int result;
        while ((result = net.exchange(op, id, arg, in, out)) == -1) {
            if (System.nanoTime() - deadline >= 0) {
                throw new AssertionError(operation + " still pending");
            }
            Thread.yield();
        }
        return result;
    }

    private static int open(Sockets net, int op, long id, int port) {
        ByteBuffer host = ByteBuffer.wrap("127.0.0.1".getBytes(StandardCharsets.US_ASCII));
        ByteBuffer reply = ByteBuffer.allocate(512);
        String operation = op == Sockets.LISTEN ? "LISTEN" : "CONNECT";
        int result = awaitExchange(operation, net, op, id, port, host, reply);
        if (result < 0) throw new AssertionError("open failed: " + result);
        return Short.toUnsignedInt(reply.getShort(0));
    }

    private static ServerSocket listen(int port) throws Exception {
        ServerSocket server = new ServerSocket();
        server.setReuseAddress(true);
        server.bind(new InetSocketAddress("127.0.0.1", port));
        server.setSoTimeout(2000);
        return server;
    }

    public static void main(String[] args) throws Exception {
        byte[] bytes = Files.readAllBytes(Path.of(args[0]));
        ByteBuffer program = ByteBuffer.allocateDirect(bytes.length).put(bytes);
        for (int run = 1; run <= 2; run++) {
            if (!Native.begin(run)) throw new AssertionError("previous run still active");
            Sockets net = new Sockets(run);
            // These sockets belong to the bridge alone, so only FINISH can close them.
            int port = open(net, Sockets.LISTEN, Long.MAX_VALUE, 0);
            net.exchange(Sockets.ACCEPT, Long.MAX_VALUE, Long.MAX_VALUE - 3, null, null);
            try (ServerSocket server = listen(0)) {
                open(net, Sockets.CONNECT, Long.MAX_VALUE - 1, server.getLocalPort());
                open(net, Sockets.CONNECT, Long.MAX_VALUE - 2, server.getLocalPort());
                try (Socket peer = server.accept(); Socket buffered = server.accept()) {
                    byte[] tail = {1, 2, 3};
                    buffered.setSoTimeout(2000);
                    net.exchange(Sockets.CLOSE, Long.MAX_VALUE - 2, 30_000L << 32, ByteBuffer.wrap(tail), null);
                    if (!Arrays.equals(tail, buffered.getInputStream().readAllBytes())) throw new AssertionError("tail");
                    Native.resize(400, 800, 800);
                    // The tcp program never calls the store, so it has no context here.
                    Native.run(program, bytes.length, net, new Store(null), new Sound(null), new Pictures(null), new Extras(null));
                    peer.setSoTimeout(2000);
                    if (peer.getInputStream().read() != -1) throw new AssertionError("socket still open");
                }
            }
            try (ServerSocket rebound = listen(port)) {
                if (rebound.getLocalPort() != port) throw new AssertionError("listener still open");
            }
        }
        checkIdleDuringAbandonedRead();
        checkUntrustedTls();
        checkCloseDuringStalledHandshake();
        checkGracefulTlsCloseWithFullBuffer();
    }

    private static void checkIdleDuringAbandonedRead() throws Exception {
        try (ServerSocket server = listen(0)) {
            Sockets net = new Sockets(3);
            try {
                open(net, Sockets.CONNECT, 1, server.getLocalPort());
                try (Socket peer = server.accept()) {
                    ByteBuffer reply = ByteBuffer.allocate(512);
                    if (net.exchange(3, 1, 1, null, reply) != -1) throw new AssertionError("read did not park");
                    if (net.exchange(11, 1, 0, null, reply) != 1) {
                        throw new AssertionError("idle probe waited on an abandoned read");
                    }
                    checkPublishedInputBeforeReadCompletion(net, reply);
                    peer.getOutputStream().write('x');
                    int state = awaitExchange("READ", net, 3, 1, 1, null, reply);
                    if (state != 1 || reply.get(0) != 'x') throw new AssertionError("read lost its bytes");

                    if (net.exchange(11, 1, 0, null, reply) != -1) {
                        throw new AssertionError("a new probe must wait for its own check");
                    }
                    state = awaitExchange("PROBE", net, 11, 1, 0, null, reply);
                    if (state != 1) throw new AssertionError("probe did not report idle input");
                }
            } finally {
                net.finish();
            }
        }
    }

    private static void checkPublishedInputBeforeReadCompletion(Sockets net, ByteBuffer reply)
            throws ReflectiveOperationException {
        synchronized (net) {
            var links = Sockets.class.getDeclaredField("links");
            links.setAccessible(true);
            Object link = ((java.util.Map<?, ?>) links.get(net)).get(1L);
            var input = link.getClass().getDeclaredField("input");
            input.setAccessible(true);
            var count = link.getClass().getDeclaredField("count");
            count.setAccessible(true);
            try {
                for (byte[] bytes : new byte[][] { { 'x' }, {} }) {
                    input.set(link, bytes);
                    count.setInt(link, bytes.length);
                    int state = net.exchange(11, 1, 0, null, reply);
                    if (state != 0) {
                        throw new AssertionError("probe missed published input of length "
                                + bytes.length + ": " + state);
                    }
                }
            } finally {
                input.set(link, null);
                count.setInt(link, 0);
            }
        }
    }

    private static void checkCloseDuringStalledHandshake() throws Exception {
        try (ServerSocket silent = listen(0);
             ServerSocket other = listen(0)) {
            Sockets net = new Sockets(4);
            byte[] host = "localhost".getBytes(StandardCharsets.UTF_8);
            ByteBuffer in = ByteBuffer.allocate(4 + host.length);
            in.putInt(host.length).put(host).flip();
            ByteBuffer reply = ByteBuffer.allocate(512);
            int state = net.exchange(Sockets.CONNECT_TLS, 1, silent.getLocalPort(), in, reply);
            if (state != -1) throw new AssertionError("expected PENDING, got " + state);
            try (Socket accepted = silent.accept()) {
                // Give openTls a moment to enter startHandshake() before closing.
                Thread.sleep(50);
                net.exchange(Sockets.CLOSE, 1, 0, null, null);
                open(net, Sockets.CONNECT, 2, other.getLocalPort());
                try (Socket otherPeer = other.accept()) {
                    net.finish();
                }
            }
        }
    }

    private static void checkGracefulTlsCloseWithFullBuffer() throws Exception {
        Path ksPath = Path.of("target/android/test-tls-trusted.p12");
        Files.createDirectories(ksPath.getParent());
        Files.deleteIfExists(ksPath);
        char[] pass = "changeit".toCharArray();
        SSLContext original = SSLContext.getDefault();
        try {
            Process keytool = new ProcessBuilder(
                    "keytool", "-genkeypair",
                    "-keystore", ksPath.toString(),
                    "-storetype", "PKCS12",
                    "-storepass", "changeit",
                    "-alias", "test",
                    "-keyalg", "RSA",
                    "-keysize", "2048",
                    "-validity", "1",
                    "-dname", "CN=localhost",
                    "-ext", "SAN=dns:localhost")
                    .redirectErrorStream(true)
                    .start();
            if (keytool.waitFor() != 0) throw new AssertionError("keytool failed");

            KeyStore ks = KeyStore.getInstance("PKCS12");
            try (InputStream in = Files.newInputStream(ksPath)) {
                ks.load(in, pass);
            }
            KeyManagerFactory kmf = KeyManagerFactory.getInstance(KeyManagerFactory.getDefaultAlgorithm());
            kmf.init(ks, pass);
            TrustManagerFactory tmf = TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm());
            tmf.init(ks);
            SSLContext ssl = SSLContext.getInstance("TLS");
            ssl.init(kmf.getKeyManagers(), tmf.getTrustManagers(), null);
            SSLContext.setDefault(ssl);

            try (SSLServerSocket server = (SSLServerSocket) ssl.getServerSocketFactory()
                    .createServerSocket(0, 1, java.net.InetAddress.getByName("127.0.0.1"))) {
                server.setSoTimeout(5000);
                java.util.concurrent.CountDownLatch stopServer = new java.util.concurrent.CountDownLatch(1);
                Thread peer = new Thread(() -> {
                    try (SSLSocket client = (SSLSocket) server.accept()) {
                        client.startHandshake();
                        client.getInputStream().read();
                        // Stop reading so the client's send buffer fills and close_notify blocks.
                        stopServer.await();
                    } catch (Throwable ignored) {}
                });
                peer.start();

                Sockets net = new Sockets(5);
                byte[] host = "localhost".getBytes(StandardCharsets.UTF_8);
                ByteBuffer in = ByteBuffer.allocate(4 + host.length);
                in.putInt(host.length).put(host).flip();
                ByteBuffer reply = ByteBuffer.allocate(512);
                int result = awaitExchange("CONNECT_TLS", net, Sockets.CONNECT_TLS,
                        1, server.getLocalPort(), in, reply);
                if (result < 0) throw new AssertionError("trusted TLS connect failed: " + result);

                if (net.exchange(10, 1, 0, null, reply) != 0) {
                    throw new AssertionError("TLS EOF was clean before a close notification");
                }

                // Send 1 byte so the peer enters its wait, then fill the buffer and close with a 200 ms linger.
                ByteBuffer one = ByteBuffer.wrap(new byte[] { 'x' });
                net.exchange(4, 1, 0, one, reply); // WRITE
                awaitExchange("SENT", net, 5, 1, 0, null, reply);

                byte[] tail = new byte[8 * 1024 * 1024];
                net.exchange(Sockets.CLOSE, 1, 200L << 32, ByteBuffer.wrap(tail), null);

                long deadline = System.currentTimeMillis() + 2000;
                while (System.currentTimeMillis() < deadline) {
                    boolean alive = Thread.getAllStackTraces().keySet().stream()
                            .anyMatch(t -> t.isAlive() && (t.getName().equals("agentica TLS close")
                                    || t.getName().equals("agentica TCP write")));
                    if (!alive) break;
                    Thread.sleep(25);
                }
                boolean stillAlive = Thread.getAllStackTraces().keySet().stream()
                        .anyMatch(t -> t.isAlive() && (t.getName().equals("agentica TLS close")
                                || t.getName().equals("agentica TCP write")));
                stopServer.countDown();
                peer.join(2000);
                net.finish();
                if (stillAlive) {
                    throw new AssertionError("TLS close thread stayed alive past 200 ms lingerMs");
                }
            }
        } finally {
            SSLContext.setDefault(original);
            Files.deleteIfExists(ksPath);
        }
    }

    private static void checkUntrustedTls() throws Exception {
        Path ksPath = Path.of("target/android/test-tls.p12");
        Files.createDirectories(ksPath.getParent());
        Files.deleteIfExists(ksPath);
        char[] pass = "changeit".toCharArray();
        try {
            Process keytool = new ProcessBuilder(
                    "keytool", "-genkeypair",
                    "-keystore", ksPath.toString(),
                    "-storetype", "PKCS12",
                    "-storepass", "changeit",
                    "-alias", "test",
                    "-keyalg", "RSA",
                    "-keysize", "2048",
                    "-validity", "1",
                    "-dname", "CN=localhost")
                    .redirectErrorStream(true)
                    .start();
            if (keytool.waitFor() != 0) throw new AssertionError("keytool failed");

            KeyStore ks = KeyStore.getInstance("PKCS12");
            try (InputStream in = Files.newInputStream(ksPath)) {
                ks.load(in, pass);
            }
            KeyManagerFactory kmf = KeyManagerFactory.getInstance(KeyManagerFactory.getDefaultAlgorithm());
            kmf.init(ks, pass);
            SSLContext ssl = SSLContext.getInstance("TLS");
            ssl.init(kmf.getKeyManagers(), null, null);

            try (SSLServerSocket server = (SSLServerSocket) ssl.getServerSocketFactory()
                    .createServerSocket(0, 1, java.net.InetAddress.getByName("127.0.0.1"))) {
                server.setSoTimeout(3000);
                Thread peer = new Thread(() -> {
                    try (SSLSocket client = (SSLSocket) server.accept()) {
                        client.startHandshake();
                    } catch (Throwable ignored) {}
                });
                peer.start();

                Sockets net = new Sockets(3);
                byte[] host = "localhost".getBytes(StandardCharsets.UTF_8);
                ByteBuffer in = ByteBuffer.allocate(4 + host.length);
                in.putInt(host.length).put(host).flip();
                ByteBuffer reply = ByteBuffer.allocate(512);
                int result = awaitExchange("CONNECT_TLS", net, Sockets.CONNECT_TLS,
                        1, server.getLocalPort(), in, reply);
                if (result != -7) {
                    throw new AssertionError("expected untrusted TLS refusal (-7), got " + result);
                }
                net.exchange(Sockets.CLOSE, 1, 0, null, null);
                net.finish();
                peer.join(2000);
            }
        } finally {
            Files.deleteIfExists(ksPath);
        }
    }
}
