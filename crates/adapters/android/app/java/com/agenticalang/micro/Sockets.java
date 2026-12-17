package com.agenticalang.micro;

import android.system.ErrnoException;
import android.system.OsConstants;
import java.io.Closeable;
import java.io.IOException;
import java.io.OutputStream;
import java.net.*;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.concurrent.ScheduledThreadPoolExecutor;
import java.util.concurrent.TimeUnit;

/** Blocking Java sockets. Only the VM thread calls exchange. */
final class Sockets {
    private static final int CONNECT = 0, LISTEN = 1, ACCEPT = 2, READ = 3,
            WRITE = 4, SENT = 5, CLOSE = 6, FINISH = 7;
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
    private final Set<Link> lingering = new HashSet<>();
    private boolean stopped;

    Sockets(long session) {
        this.session = session;
    }

    private interface Work {
        void run() throws Throwable;
    }

    private static void shut(Closeable socket) {
        if (socket != null) {
            try { socket.close(); } catch (IOException ignored) {}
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
        if (code == OsConstants.ECONNREFUSED || failure instanceof ConnectException && code == 0) return -3;
        if (code == OsConstants.ETIMEDOUT || failure instanceof SocketTimeoutException) return -4;
        if (code == OsConstants.EPIPE || code == OsConstants.ECONNRESET || code == OsConstants.ENOTCONN
                || code == OsConstants.ECONNABORTED || failure instanceof SocketException && code == 0) return -5;
        return -6;
    }

    private static byte[] take(ByteBuffer in) {
        byte[] bytes = new byte[in.remaining()];
        in.get(bytes);
        return bytes;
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

    private final class Link {
        Socket socket;
        ServerSocket server;
        Closeable opening;
        Socket accepted;
        boolean closed;
        byte[] output;
        ExecutorService reader, writer;
        Job open, read, write;
        byte[] input;
        int count;

        boolean opening(Closeable candidate) {
            synchronized (Sockets.this) {
                if (closed) return false;
                opening = candidate;
                return true;
            }
        }

        void open(String host, int port, boolean listen) throws Throwable {
            IOException failed = new UnknownHostException(host);
            for (InetAddress address : InetAddress.getAllByName(host)) {
                Closeable candidate = listen ? new ServerSocket() : new Socket(Proxy.NO_PROXY);
                boolean keep = false;
                try {
                    if (!opening(candidate)) return;
                    InetSocketAddress endpoint = new InetSocketAddress(address, port);
                    if (listen) ((ServerSocket) candidate).bind(endpoint);
                    else {
                        ((Socket) candidate).connect(endpoint);
                        ((Socket) candidate).setTcpNoDelay(true);
                    }
                    synchronized (Sockets.this) {
                        if (closed) return;
                        if (listen) server = (ServerSocket) candidate;
                        else socket = (Socket) candidate;
                        opening = null;
                        keep = true;
                    }
                    return;
                } catch (IOException e) {
                    failed = e;
                } finally {
                    if (!keep) shut(candidate);
                }
            }
            throw failed;
        }

        void accept() throws Throwable {
            while (!Thread.currentThread().isInterrupted()) {
                Socket next;
                try {
                    next = server.accept();
                } catch (IOException e) {
                    int code = errno(e);
                    if (code != OsConstants.ECONNABORTED && code != OsConstants.EMFILE
                            && code != OsConstants.ENFILE && code != OsConstants.EINTR) throw e;
                    Thread.sleep(25);
                    continue;
                }
                boolean keep;
                synchronized (Sockets.this) {
                    keep = !closed;
                    if (keep) accepted = next;
                }
                if (!keep) shut(next);
                return;
            }
        }

        void read(int size) throws IOException {
            byte[] chunk = new byte[size];
            int got = Math.max(0, socket.getInputStream().read(chunk));
            synchronized (Sockets.this) {
                if (!closed) {
                    input = chunk;
                    count = got;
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

        void close(byte[] tail, int copied, long lingerMs, boolean graceful) {
            closed = true;
            if (reader != null) reader.shutdownNow();
            input = null;
            if (tail == null || socket == null) {
                output = null;
                if (writer != null) writer.shutdownNow();
                new Thread(() -> dispose(graceful), "agentica TCP close").start();
                return;
            }
            lingering.add(this);
            Future<?> timeout = deadlines.schedule(() -> shut(socket), lingerMs, TimeUnit.MILLISECONDS);
            if (writer == null) writer = worker("write");
            writer.execute(() -> {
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
                    timeout.cancel(false);
                    synchronized (Sockets.this) { lingering.remove(this); }
                }
            });
            writer.shutdown();
        }

        void dispose(boolean graceful) {
            if (socket != null && graceful) {
                try { socket.shutdownInput(); } catch (IOException ignored) {}
                try { socket.shutdownOutput(); } catch (IOException ignored) {}
            }
            shut(socket);
            shut(server);
            shut(opening);
            shut(accepted);
        }
    }

    private static ExecutorService worker(String name) {
        return Executors.newSingleThreadExecutor(job -> new Thread(job, "agentica TCP " + name));
    }

    synchronized int exchange(int op, long id, long arg, ByteBuffer in, ByteBuffer out) {
        if (op == FINISH) {
            finish();
            return 0;
        }
        if (stopped) return op == CLOSE ? 0 : error(new SocketException("socket closed"), out);
        Link link = links.get(id);
        if (op == CONNECT || op == LISTEN) {
            if (link == null) {
                Link fresh = new Link();
                Job job = fresh.open = new Job();
                links.put(id, fresh);
                String host = new String(take(in), StandardCharsets.UTF_8);
                new Thread(() -> job.perform(id, () -> fresh.open(host, (int) arg, op == LISTEN)),
                        "agentica TCP open").start();
                return PENDING;
            }
            int state = link.open.status(out);
            if (state < 0) return state;
            return op == CONNECT
                    ? endpoint(link.socket.getInetAddress(), link.socket.getPort(), out)
                    : endpoint(link.server.getInetAddress(), link.server.getLocalPort(), out);
        }
        if (op == CLOSE) {
            if (link != null) {
                links.remove(id);
                link.close(in.hasRemaining() ? take(in) : null, (int) arg, arg >>> 32,
                        link.write == null || link.write.done);
            }
            return 0;
        }
        if (link == null) return error(new SocketException("socket closed"), out);
        switch (op) {
            case ACCEPT:
            case READ:
                if (link.read == null) {
                    Job job = link.read = new Job();
                    if (link.reader == null) link.reader = worker(op == ACCEPT ? "accept" : "read");
                    link.reader.execute(() -> job.perform(id, () -> {
                        if (op == ACCEPT) link.accept();
                        else link.read((int) arg);
                    }));
                    return PENDING;
                }
                int state = link.read.status(out);
                if (state < 0) return state;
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
            default:
                return -6;
        }
    }

    synchronized void finish() {
        for (Link link : links.values()) link.close(null, 0, 0, false);
        links.clear();
    }

    synchronized void stop() {
        stopped = true;
        finish();
        for (Link link : lingering) deadlines.execute(() -> shut(link.socket));
    }
}
