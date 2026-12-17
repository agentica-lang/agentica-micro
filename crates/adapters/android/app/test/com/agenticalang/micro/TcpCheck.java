package com.agenticalang.micro;

import java.nio.ByteBuffer;
import java.nio.file.Files;
import java.nio.file.Path;

public final class TcpCheck {
    public static void main(String[] args) throws Exception {
        byte[] bytes = Files.readAllBytes(Path.of(args[0]));
        ByteBuffer program = ByteBuffer.allocateDirect(bytes.length).put(bytes);
        ByteBuffer frame = ByteBuffer.allocateDirect(Native.FRAME_BYTES);
        for (int run = 0; run < 2; run++) {
            Native.start(program, bytes.length);
            Native.resize(400, 800, 800);
            while (Native.frame(frame) >= 0) Thread.yield();
        }
    }
}
