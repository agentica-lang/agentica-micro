package com.agenticalang.micro;

import android.os.Build;
import android.system.ErrnoException;
import android.system.OsConstants;
import java.io.Closeable;
import java.io.EOFException;
import java.io.FilterInputStream;
import java.io.InputStream;
import java.io.IOException;
import java.io.OutputStream;
import java.net.*;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.concurrent.ScheduledThreadPoolExecutor;
import java.util.concurrent.TimeUnit;
import javax.net.ssl.SNIHostName;
import javax.net.ssl.SSLContext;
import javax.net.ssl.SSLException;
import javax.net.ssl.SSLHandshakeException;
import javax.net.ssl.SSLParameters;
import javax.net.ssl.SSLSocket;
import javax.net.ssl.SSLSocketFactory;

/** Blocking Java sockets. Only the VM thread calls exchange. */
final class Sockets {
    static final int CONNECT = 0, LISTEN = 1, ACCEPT = 2, CLOSE = 6, CONNECT_TLS = 7;
    private static final int READ = 3, WRITE = 4, SENT = 5, ALPN = 8, CLOSE_WRITE = 9, CLEAN_EOF = 10, PROBE = 11;
    private static final int PENDING = -1;
    private static final int CHUNK = 16 * 1024;
    private static final ScheduledThreadPoolExecutor deadlines = new ScheduledThreadPoolExecutor(1);
    static {
        deadlines.setRemoveOnCancelPolicy(true);
        deadlines.setKeepAliveTime(1, TimeUnit.SECONDS);
        deadlines.allowCoreThreadTimeOut(true);
    }

    private final long session;
    private final Map<Long, Link> links = new HashMap<>();

    Sockets(long session) {
        this.session = session;
    }

    private interface Work {
        void run() throws Throwable;
    }

    private static void shut(Closeable socket) {
        if (socket != null) {
            try { socket.close(); } catch (Throwable ignored) {}
        }
    }

    private static int errno(Throwable error) {
        for (Throwable cause = error; cause != null; cause = cause.getCause()) {
            if (cause instanceof ErrnoException) return ((ErrnoException) cause).errno;
        }
        return 0;
    }

    private static int error(Throwable failure, ByteBuffer out) {
        int code = errno(failure);
        out.putInt(code);
        byte[] text = failure.toString().getBytes(StandardCharsets.UTF_8);
        out.put(text, 0, Math.min(text.length, out.remaining() - 1));
        out.put((byte) 0);
        if (failure instanceof UnknownHostException) return -2;
        if (failure instanceof SocketTimeoutException) return -4;
        if (failure instanceof SSLException || failure instanceof GeneralSecurityException) return -7;
        if (code == 0) {
            if (failure instanceof ConnectException) return -3;
            if (failure instanceof SocketException && !(failure instanceof BindException)) return -5;
        } else {
            if (code == OsConstants.ECONNREFUSED) return -3;
            if (code == OsConstants.ETIMEDOUT) return -4;
            if (code == OsConstants.EPIPE || code == OsConstants.ECONNRESET || code == OsConstants.ENOTCONN
                    || code == OsConstants.ECONNABORTED) return -5;
        }
        return -6;
    }

    private static byte[] take(ByteBuffer in) {
        byte[] bytes = new byte[in.remaining()];
        in.get(bytes);
        return bytes;
    }

    private static boolean isIpLiteral(String host) {
        if (host.indexOf(':') >= 0) return true;
        String[] parts = host.split("\\.", -1);
        if (parts.length < 1 || parts.length > 4) return false;
        for (String part : parts) {
            if (!isIpv4Part(part)) return false;
        }
        return true;
    }

    private static boolean isIpv4Part(String part) {
        if (part.isEmpty()) return false;
        if (part.startsWith("0x") || part.startsWith("0X")) {
            if (part.length() == 2) return false;
            for (int i = 2; i < part.length(); i++) {
                char c = part.charAt(i);
                if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F'))) {
                    return false;
                }
            }
            return true;
        }
        for (int i = 0; i < part.length(); i++) {
            char c = part.charAt(i);
            if (c < '0' || c > '9') return false;
        }
        return true;
    }

    private static int endpoint(InetAddress address, int port, ByteBuffer out) {
        String ip = address == null ? "" : address.getHostAddress().split("%", 2)[0];
        byte[] bytes = ip.getBytes(StandardCharsets.UTF_8);
        out.putShort((short) port).put(bytes);
        return bytes.length;
    }

    private final class Job {
        boolean done;
        Throwable failure;

        void perform(long id, Work work) {
            Throwable failed = null;
            try { work.run(); } catch (Throwable problem) { failed = problem; }
            synchronized (Sockets.this) {
                failure = failed;
                done = true;
                if (links.containsKey(id)) Native.news(session, id);
            }
        }

        int status(ByteBuffer out) {
            return !done ? PENDING : failure != null ? error(failure, out) : 0;
        }
    }

    private static final class TlsTransport extends Socket {
        boolean readThroughStream, eof;

        TlsTransport() {
            super(Proxy.NO_PROXY);
        }

        // Conscrypt can report either TLS close_notify or a bare TCP FIN as -1.
        @Override public InputStream getInputStream() throws IOException {
            return new FilterInputStream(super.getInputStream()) {
                @Override public int read() throws IOException {
                    readThroughStream = true;
                    int got = in.read();
                    if (got < 0) eof = true;
                    return got;
                }

                @Override public int read(byte[] bytes, int offset, int length) throws IOException {
                    readThroughStream = true;
                    int got = in.read(bytes, offset, length);
                    if (got < 0) eof = true;
                    return got;
                }
            };
        }
    }

    private final class Link {
        Socket socket;
        Socket plainSocket;
        ServerSocket server;
        Closeable opening;
        Socket accepted;
        boolean closed, disposed;
        byte[] output;
        ExecutorService reader, writer;
        CountDownLatch accepting;
        Job open, read, write;
        byte[] input;
        int count;
        String alpn = "";
        boolean cleanEof, readIsProbe;

        boolean opening(Closeable candidate) {
            synchronized (Sockets.this) {
                if (closed) return false;
                opening = candidate;
                return true;
            }
        }

        Socket connectPlain(String host, int port, boolean tls) throws Throwable {
            IOException failed = new UnknownHostException(host);
            InetAddress[] addresses = InetAddress.getAllByName(host);
            for (int i = 0; i < addresses.length; i++) {
                Socket candidate = tls ? new TlsTransport() : new Socket(Proxy.NO_PROXY);
                if (!opening(candidate)) {
                    shut(candidate);
                    return null;
                }
                try {
                    candidate.connect(new InetSocketAddress(addresses[i], port),
                            i + 1 < addresses.length ? 3000 : 0);
                    candidate.setTcpNoDelay(true);
                    return candidate;
                } catch (IOException e) {
                    failed = e;
                    synchronized (Sockets.this) {
                        if (opening == candidate) {
                            opening = null;
                            shut(candidate);
                        }
                    }
                }
            }
            throw failed;
        }

        void open(String host, int port, boolean listen) throws Throwable {
            if (!listen) {
                Socket plain = connectPlain(host, port, false);
                if (plain == null) return;
                boolean abort = false;
                synchronized (Sockets.this) {
                    if (closed) {
                        if (opening == plain) opening = null;
                        abort = true;
                    } else {
                        socket = plain;
                        opening = null;
                    }
                }
                if (abort) shut(plain);
                return;
            }
            IOException failed = new UnknownHostException(host);
            InetAddress[] addresses = InetAddress.getAllByName(host);
            for (int i = 0; i < addresses.length; i++) {
                ServerSocket candidate = new ServerSocket();
                if (!opening(candidate)) {
                    shut(candidate);
                    return;
                }
                try {
                    candidate.setReuseAddress(true);
                    candidate.bind(new InetSocketAddress(addresses[i], port));
                    synchronized (Sockets.this) {
                        if (closed) return;
                        server = candidate;
                        opening = null;
                    }
                    return;
                } catch (IOException e) {
                    failed = e;
                } finally {
                    synchronized (Sockets.this) {
                        if (opening == candidate) {
                            opening = null;
                            shut(candidate);
                        }
                    }
                }
            }
            throw failed;
        }

        void openTls(String host, int port, String[] alpnList) throws Throwable {
            String tlsHost = host.endsWith(".") && host.length() > 1
                    ? host.substring(0, host.length() - 1)
                    : host;
            Socket plain = connectPlain(host, port, true);
            if (plain == null) return;
            SSLSocket ssl = null;
            try {
                SSLSocketFactory factory = SSLContext.getDefault().getSocketFactory();
                ssl = (SSLSocket) factory.createSocket(plain, tlsHost, port, true);
                boolean abort = false;
                synchronized (Sockets.this) {
                    if (closed) {
                        if (opening == plain) opening = null;
                        abort = true;
                    } else {
                        plainSocket = plain;
                        opening = ssl;
                    }
                }
                if (abort) {
                    shut(plain);
                    shut(ssl);
                    return;
                }
                SSLParameters params = ssl.getSSLParameters();
                params.setEndpointIdentificationAlgorithm("HTTPS");
                if (!isIpLiteral(tlsHost)) {
                    try {
                        params.setServerNames(Collections.singletonList(new SNIHostName(tlsHost)));
                    } catch (IllegalArgumentException e) {
                        throw new SSLHandshakeException("invalid TLS host name: " + e.getMessage());
                    }
                } else {
                    params.setServerNames(Collections.emptyList());
                }
                List<String> enabled = new ArrayList<>();
                for (String p : ssl.getSupportedProtocols()) {
                    if ("TLSv1.3".equals(p) || "TLSv1.2".equals(p)) enabled.add(p);
                }
                params.setProtocols(enabled.toArray(new String[0]));
                boolean canAlpn = Build.VERSION.SDK_INT == 0 || Build.VERSION.SDK_INT >= 29;
                if (canAlpn && alpnList.length > 0) params.setApplicationProtocols(alpnList);
                ssl.setSSLParameters(params);
                try {
                    ssl.startHandshake();
                } catch (EOFException e) {
                    throw new SSLHandshakeException("TLS handshake closed by peer");
                }
                String negotiated = canAlpn ? ssl.getApplicationProtocol() : "";
                synchronized (Sockets.this) {
                    if (closed) return;
                    alpn = negotiated != null ? negotiated : "";
                    socket = ssl;
                    opening = null;
                }
            } finally {
                Socket toShutPlain = null;
                SSLSocket toShutSsl = null;
                synchronized (Sockets.this) {
                    if (opening == plain) {
                        opening = null;
                        toShutPlain = plain;
                    } else if (ssl != null && opening == ssl) {
                        opening = null;
                        toShutSsl = ssl;
                        toShutPlain = plain;
                    }
                }
                shut(toShutPlain);
                shut(toShutSsl);
            }
        }

        Socket acceptSocket() throws IOException {
            CountDownLatch returned = new CountDownLatch(1);
            synchronized (Sockets.this) {
                if (closed) return null;
                accepting = returned;
            }
            try { return server.accept(); }
            finally { returned.countDown(); }
        }

        void accept() throws Throwable {
            while (!Thread.currentThread().isInterrupted()) {
                Socket next;
                try {
                    next = acceptSocket();
                } catch (IOException e) {
                    int code = errno(e);
                    if (server.isClosed() || code == 0 || code != OsConstants.ECONNABORTED
                            && code != OsConstants.EMFILE && code != OsConstants.ENFILE
                            && code != OsConstants.EINTR) throw e;
                    Thread.sleep(25);
                    continue;
                }
                synchronized (Sockets.this) {
                    if (!closed) {
                        accepted = next;
                        return;
                    }
                }
                shut(next);
                return;
            }
        }

        void read(int size, boolean probe) throws IOException {
            byte[] chunk = new byte[size];
            int got;
            boolean clean = true;
            if (probe) socket.setSoTimeout(1);
            try {
                got = Math.max(0, socket.getInputStream().read(chunk));
            } catch (SocketTimeoutException e) {
                if (probe) return;
                throw e;
            } catch (EOFException e) {
                if (socket instanceof SSLSocket) {
                    got = 0;
                    clean = false;
                } else {
                    throw e;
                }
            } finally {
                if (probe && !socket.isClosed()) socket.setSoTimeout(0);
            }
            synchronized (Sockets.this) {
                if (!closed) {
                    input = chunk;
                    count = got;
                    if (got == 0 && plainSocket instanceof TlsTransport) {
                        TlsTransport transport = (TlsTransport) plainSocket;
                        cleanEof = clean && transport.readThroughStream && !transport.eof;
                    }
                }
            }
        }

        void write() throws IOException {
            byte[] bytes;
            synchronized (Sockets.this) {
                bytes = output;
                output = null;
            }
            if (bytes != null) socket.getOutputStream().write(bytes);
        }

        void close(ByteBuffer in, int copied, long lingerMs, boolean graceful) {
            closed = true;
            boolean isTls = socket instanceof SSLSocket || opening instanceof SSLSocket;
            Socket plain = plainSocket;
            Future<?> timeout = null;
            try {
                if (reader != null) reader.shutdownNow();
                input = null;
                boolean noTail = in == null || !in.hasRemaining() || socket == null;
                if (isTls && lingerMs > 0) {
                    timeout = deadlines.schedule(() -> shut(plain), lingerMs, TimeUnit.MILLISECONDS);
                } else if (!isTls && !noTail) {
                    timeout = deadlines.schedule(() -> dispose(false), lingerMs, TimeUnit.MILLISECONDS);
                }
                Future<?> deadline = timeout;
                if (noTail) {
                    output = null;
                    if (writer != null) writer.shutdownNow();
                    if (isTls) {
                        new Thread(() -> {
                            try { dispose(graceful); }
                            finally { if (deadline != null) deadline.cancel(false); }
                        }, "agentica TLS close").start();
                    } else {
                        dispose(graceful);
                    }
                    return;
                }
                byte[] tail = take(in);
                if (writer == null) writer = worker("write");
                writer.execute(() -> drain(tail, copied, deadline));
                writer.shutdown();
            } catch (Throwable failed) {
                if (timeout != null) timeout.cancel(false);
                if (isTls) {
                    shut(plain);
                    new Thread(() -> dispose(false), "agentica TLS close").start();
                } else {
                    dispose(false);
                }
                output = null;
                if (writer != null) writer.shutdownNow();
            }
        }

        void drain(byte[] tail, int copied, Future<?> deadline) {
            try {
                if (write == null || write.failure == null) {
                    OutputStream out = socket.getOutputStream();
                    for (int at = copied; at < tail.length;) {
                        int n = Math.min(CHUNK, tail.length - at);
                        out.write(tail, at, n);
                        at += n;
                    }
                }
            } catch (IOException ignored) {
            } finally {
                dispose(true);
                if (deadline != null) deadline.cancel(false);
            }
        }

        void dispose(boolean graceful) {
            Socket sock, plain, acc;
            ServerSocket srv;
            Closeable openHandle;
            CountDownLatch acceptLatch;
            synchronized (Sockets.this) {
                if (disposed) return;
                disposed = true;
                sock = socket;
                plain = plainSocket;
                srv = server;
                acceptLatch = accepting;
                openHandle = opening;
                opening = null;
                acc = accepted;
                accepted = null;
            }
            if (sock != null && graceful && !(sock instanceof SSLSocket)) {
                try { sock.shutdownInput(); } catch (Throwable ignored) {}
                try { sock.shutdownOutput(); } catch (Throwable ignored) {}
            }
            if (sock instanceof SSLSocket) {
                if (!graceful && plain != null) shut(plain);
                shut(sock);
            } else {
                shut(sock);
            }
            shut(srv);
            // The JDK releases a listener's descriptor when a blocked accept returns.
            if (acceptLatch != null) {
                try { acceptLatch.await(); }
                catch (InterruptedException interrupted) { Thread.currentThread().interrupt(); }
            }
            if (openHandle instanceof SSLSocket) {
                if (plain != null) shut(plain);
                shut(openHandle);
            } else {
                shut(openHandle);
            }
            shut(acc);
        }
    }

    private static ExecutorService worker(String name) {
        return Executors.newSingleThreadExecutor(job -> new Thread(job, "agentica TCP " + name));
    }

    synchronized int exchange(int op, long id, long arg, ByteBuffer in, ByteBuffer out) {
        Link link = links.get(id);
        if (op == CONNECT || op == LISTEN || op == CONNECT_TLS) {
            if (link == null) {
                Link fresh = new Link();
                Job job = fresh.open = new Job();
                links.put(id, fresh);
                if (op == CONNECT_TLS) {
                    int hostLen = in.getInt();
                    byte[] hostBytes = new byte[hostLen];
                    in.get(hostBytes);
                    String host = new String(hostBytes, StandardCharsets.UTF_8);
                    List<String> alpnList = new ArrayList<>();
                    while (in.hasRemaining()) {
                        byte[] proto = new byte[Byte.toUnsignedInt(in.get())];
                        in.get(proto);
                        alpnList.add(new String(proto, StandardCharsets.UTF_8));
                    }
                    String[] protos = alpnList.toArray(new String[0]);
                    new Thread(() -> job.perform(id, () -> fresh.openTls(host, (int) arg, protos)),
                            "agentica TLS open").start();
                } else {
                    String host = new String(take(in), StandardCharsets.UTF_8);
                    new Thread(() -> job.perform(id, () -> fresh.open(host, (int) arg, op == LISTEN)),
                            "agentica TCP open").start();
                }
                return PENDING;
            }
            int state = link.open.status(out);
            if (state < 0) return state;
            return op == LISTEN
                    ? endpoint(link.server.getInetAddress(), link.server.getLocalPort(), out)
                    : endpoint(link.socket.getInetAddress(), link.socket.getPort(), out);
        }
        if (op == CLOSE) {
            if (link != null) {
                try {
                    link.close(in, (int) arg, arg >>> 32, link.write == null || link.write.done);
                } finally {
                    links.remove(id);
                }
            }
            return 0;
        }
        if (link == null) return error(new SocketException("socket closed"), out);
        switch (op) {
            case ACCEPT:
            case READ:
            case PROBE:
                if (link.read == null) {
                    Job job = link.read = new Job();
                    link.readIsProbe = op == PROBE;
                    if (link.reader == null) link.reader = worker(op == ACCEPT ? "accept" : "read");
                    link.reader.execute(() -> job.perform(id, () -> {
                        if (op == ACCEPT) link.accept();
                        else link.read(op == PROBE ? 1 : (int) arg, op == PROBE);
                    }));
                    return PENDING;
                }
                if (op == PROBE && link.input != null) return 0;
                int state = link.read.status(out);
                if (op == PROBE && state == PENDING && !link.readIsProbe) return 1;
                if (state < 0) return state;
                if (op == PROBE) {
                    link.read = null;
                    return 1;
                }
                if (op == READ && link.input == null) {
                    link.read = null;
                    return exchange(op, id, arg, in, out);
                }
                if (op == ACCEPT) {
                    Link next = new Link();
                    next.socket = link.accepted;
                    link.accepted = null;
                    link.read = null;
                    links.put(arg, next);
                    return endpoint(next.socket.getInetAddress(), next.socket.getPort(), out);
                }
                int count = Math.min(link.count, (int) arg);
                out.put(link.input, 0, count);
                link.count -= count;
                if (link.count == 0) {
                    link.input = null;
                    link.read = null;
                } else {
                    System.arraycopy(link.input, count, link.input, 0, link.count);
                }
                return count;
            case WRITE:
                link.output = take(in);
                Job job = link.write = new Job();
                if (link.writer == null) link.writer = worker("write");
                link.writer.execute(() -> job.perform(id, link::write));
                return PENDING;
            case SENT:
                int sent = link.write.status(out);
                if (sent != PENDING) link.write = null;
                return sent;
            case ALPN:
                byte[] bytes = link.alpn.getBytes(StandardCharsets.UTF_8);
                int n = Math.min(bytes.length, out.remaining());
                out.put(bytes, 0, n);
                return n;
            case CLOSE_WRITE:
                if (link.socket != null && !(link.socket instanceof SSLSocket)) {
                    try { link.socket.shutdownOutput(); } catch (Throwable ignored) {}
                }
                return 0;
            case CLEAN_EOF:
                return (!(link.socket instanceof SSLSocket) || link.cleanEof) ? 1 : 0;
            default:
                return -6;
        }
    }

    synchronized void finish() {
        for (Link link : links.values()) {
            try { link.close(null, 0, 0, false); } catch (Throwable ignored) {}
        }
        links.clear();
    }
}
