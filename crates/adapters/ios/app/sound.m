// The sounds of the program: 8 players for the plays of its clips and one for its
// music, in one `AVAudioEngine`. Rust has the samples (`src/sound.rs`).
#import <AVFoundation/AVFoundation.h>
#import <notify.h>
#import <stdatomic.h>

// `src/app.rs` has the other side.
bool micro_ios_track_open(void *track, double *rate, size_t *channels);
size_t micro_ios_track_fill(void *track, float *samples, size_t frames);
void micro_ios_track_close(void *track);

enum { STREAMS = 8, PARTS = 4 };

@interface Stream : NSObject {
  @public
    AVAudioPlayerNode *node;
    AVAudioUnitVarispeed *speed;
    AVAudioFormat *format;
    // 0 when nothing of it sounds.
    int32_t number;
}
@end

@implementation Stream
@end

@interface Music : NSObject {
  @public
    void *track;
    size_t channels;
    AVAudioFormat *format;
    float volume;
    BOOL paused, over;
    // The next parts of it, the first of which sounds.
    NSMutableArray<AVAudioPCMBuffer *> *parts;
}
@end

@implementation Music
- (void)dealloc {
    micro_ios_track_close(track);
}
@end

// Only the blocks of `ask` use these.
static NSMutableDictionary<NSNumber *, AVAudioPCMBuffer *> *clips;
static Music *music;
// Nothing sounds without one, and the program goes on.
static AVAudioEngine *engine;
static NSArray<Stream *> *streams;
static AVAudioPlayerNode *player;
// Which start of `player` a part is of.
static int start;
static BOOL used, hidden;

static void say(const char *what, NSString *why) {
    fprintf(stderr, "ios: %s: %s\n", what, why.UTF8String);
}

// One after another, on a queue of the sounds alone: neither the program nor the
// main thread waits for it. AVFAudio throws where it cannot go on, as when the
// output went away in between.
static void ask(dispatch_block_t step) {
    static dispatch_queue_t queue;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        queue = dispatch_queue_create("sounds", dispatch_queue_attr_make_with_autorelease_frequency(
                                                    DISPATCH_QUEUE_SERIAL, DISPATCH_AUTORELEASE_FREQUENCY_WORK_ITEM));
    });
    dispatch_async(queue, ^{
        @try {
            step();
        } @catch (NSException *wrong) {
            say("a sound is lost", wrong.reason);
        }
    });
}

static AVAudioFormat *stereo(double rate) {
    return [[AVAudioFormat alloc] initStandardFormatWithSampleRate:rate channels:2];
}

// The samples of Rust have all channels together, and those of the engine do not.
// One channel is put on both sides: the mixer would make it less loud.
static AVAudioPCMBuffer *buffer(AVAudioFormat *format, const float *samples, size_t frames, size_t channels) {
    AVAudioPCMBuffer *made = [[AVAudioPCMBuffer alloc] initWithPCMFormat:format
                                                           frameCapacity:(AVAudioFrameCount)frames];
    if (!made) return nil;
    made.frameLength = (AVAudioFrameCount)frames;
    for (size_t side = 0; side < format.channelCount; side++) {
        const float *in = samples + (side < channels ? side : 0);
        float *out = made.floatChannelData[side];
        for (size_t at = 0; at < frames; at++) out[at] = in[at * channels];
    }
    return made;
}

static void feed(void);

static void schedule(AVAudioPCMBuffer *part) {
    int mine = start;
    [player scheduleBuffer:part
                        atTime:nil
                       options:0
        completionCallbackType:AVAudioPlayerNodeCompletionDataPlayedBack
             completionHandler:^(AVAudioPlayerNodeCompletionCallbackType type) {
                 ask(^{
                     if (mine != start) return;
                     [music->parts removeObjectAtIndex:0];
                     feed();
                 });
             }];
}

// A second of the music is ready, in parts.
static void feed(void) {
    size_t frames = music->format.sampleRate / PARTS;
    NSMutableData *samples = [NSMutableData dataWithLength:frames * music->channels * sizeof(float)];
    while (music->parts.count < PARTS && !music->over) {
        size_t filled = micro_ios_track_fill(music->track, samples.mutableBytes, frames);
        music->over = filled < frames;
        if (filled == 0) break;
        AVAudioPCMBuffer *part = buffer(music->format, samples.bytes, filled, music->channels);
        if (!part) break;
        [music->parts addObject:part];
        schedule(part);
    }
    if (music->parts.count == 0) music = nil;
}

// From its first part that did not sound to its end.
static void play_music(void) {
    start++;
    [player stop];
    if (!music || !engine.isRunning) return;
    [engine connect:player to:engine.mainMixerNode fromBus:0 toBus:STREAMS format:music->format];
    player.volume = music->volume;
    for (AVAudioPCMBuffer *part in music->parts) schedule(part);
    feed();
    if (music && !music->paused) [player play];
}

#if TARGET_OS_SIMULATOR
// For the check: what goes to the output, as one channel, in the file that
// MICRO_SOUND_TAP names.
static void tap(AVAudioNode *mixer) {
    static FILE *file;
    const char *name = getenv("MICRO_SOUND_TAP");
    if (!name) return;
    if (!file) file = fopen(name, "wb");
    [mixer installTapOnBus:0
                bufferSize:4096
                    format:nil
                     block:^(AVAudioPCMBuffer *part, AVAudioTime *when) {
                         static double rate;
                         if (rate != part.format.sampleRate) {
                             rate = part.format.sampleRate;
                             fprintf(stderr, "ios: the sound is in a file, %.0f Hz\n", rate);
                         }
                         AVAudioChannelCount channels = part.format.channelCount;
                         for (AVAudioFrameCount at = 0; at < part.frameLength; at++) {
                             float sum = 0;
                             for (AVAudioChannelCount one = 0; one < channels; one++) {
                                 sum += part.floatChannelData[one][at * part.stride];
                             }
                             sum /= channels;
                             fwrite(&sum, sizeof(sum), 1, file);
                         }
                         fflush(file);
                     }];
}
#endif

// A new engine, as the old one is of no use after an interruption, for another
// output, or when the media services started again. The plays of clips are over,
// and the music goes on.
static void build(void) {
    [engine stop];
    engine = nil;
    streams = nil;
    player = nil;
    start++;
    if (!used || hidden) return;
    NSError *error = nil;
    AVAudioSession *session = AVAudioSession.sharedInstance;
    if (![session setCategory:AVAudioSessionCategoryAmbient error:&error] ||
        ![session setActive:YES error:&error]) {
        return say("no sound for now", error.localizedDescription);
    }
    AVAudioEngine *made = [AVAudioEngine new];
    // With no output it has 0 Hz, which AVFAudio takes for a fault of the app.
    bool none = [made.outputNode outputFormatForBus:0].sampleRate == 0;
#if TARGET_OS_SIMULATOR
    none |= getenv("MICRO_SOUND_NONE") != NULL;
#endif
    if (none) {
        return say("no sound for now", @"there is no output");
    }
    NSMutableArray<Stream *> *all = [NSMutableArray array];
    for (int at = 0; at < STREAMS; at++) {
        Stream *stream = [Stream new];
        stream->node = [AVAudioPlayerNode new];
        stream->speed = [AVAudioUnitVarispeed new];
        [made attachNode:stream->node];
        [made attachNode:stream->speed];
        [all addObject:stream];
    }
    player = [AVAudioPlayerNode new];
    [made attachNode:player];
    // It is made, and connected to the output, when it is first asked for.
    made.mainMixerNode.outputVolume = 1;
#if TARGET_OS_SIMULATOR
    tap(made.mainMixerNode);
#endif
    if (![made startAndReturnError:&error]) return say("no sound for now", error.localizedDescription);
    engine = made;
    streams = all;
    fprintf(stderr, "ios: the sound starts\n");
    play_music();
}

static void hear(NSString *name, void (^change)(NSNotification *note)) {
    [NSNotificationCenter.defaultCenter addObserverForName:name object:nil queue:nil usingBlock:change];
}

// A program without `Sound` has no session of audio.
static void use(void) {
    if (used) return;
    used = YES;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        clips = [NSMutableDictionary dictionary];
        hear(AVAudioEngineConfigurationChangeNotification, ^(NSNotification *note) {
            ask(^{
                if (note.object == engine && !engine.isRunning) build();
            });
        });
        // Its end may not come, and then the app is active again.
        hear(AVAudioSessionInterruptionNotification, ^(NSNotification *note) {
            NSNumber *type = note.userInfo[AVAudioSessionInterruptionTypeKey];
            if (type.unsignedIntegerValue != AVAudioSessionInterruptionTypeEnded) return;
            ask(^{
                build();
            });
        });
        hear(AVAudioSessionMediaServicesWereResetNotification, ^(NSNotification *note) {
            ask(^{
                build();
            });
        });
        hear(AVAudioSessionRouteChangeNotification, ^(NSNotification *note) {
            ask(^{
                if (!engine) build();
            });
        });
#if TARGET_OS_SIMULATOR
        // For the check, as nothing there calls.
        int token;
        notify_register_dispatch("org.agentica.micro.interruption", &token, dispatch_get_main_queue(), ^(int _) {
            ask(^{
                [engine stop];
            });
            [NSNotificationCenter.defaultCenter
                postNotificationName:AVAudioSessionInterruptionNotification
                              object:nil
                            userInfo:@{AVAudioSessionInterruptionTypeKey : @(AVAudioSessionInterruptionTypeEnded)}];
        });
#endif
    });
    build();
}

// The app went to the background, or is active again: also after a call, when
// only iOS stopped the engine. Each player stands still too, or it loses what it
// has of its part when the engine starts again.
void micro_ios_sound_hide(bool hide) {
    ask(^{
        hidden = hide;
        if (!used) return;
        if (hide) {
            for (Stream *stream in streams) [stream->node pause];
            [player pause];
            return [engine pause];
        }
        if (engine.isRunning) return;
        if (!engine || ![engine startAndReturnError:nil]) return build();
        for (Stream *stream in streams) {
            if (stream->number) [stream->node play];
        }
        // It was asked for when the engine stood still already.
        if (music && music->parts.count == 0) return play_music();
        if (music && !music->paused) [player play];
    });
}

// 0 when it cannot play them. The engine takes its time to start, so the first
// clip waits for it: a play right after that is not late.
int32_t micro_ios_clip(const float *samples, size_t frames, size_t channels, double rate) {
    static _Atomic int32_t last;
    @autoreleasepool {
        AVAudioFormat *format = stereo(rate);
        AVAudioPCMBuffer *clip = format ? buffer(format, samples, frames, channels) : nil;
        if (!clip) return 0;
        int32_t number = ++last;
        dispatch_semaphore_t ready = dispatch_semaphore_create(0);
        ask(^{
            @try {
                use();
                clips[@(number)] = clip;
            } @finally {
                dispatch_semaphore_signal(ready);
            }
        });
        dispatch_semaphore_wait(ready, dispatch_time(DISPATCH_TIME_NOW, 2 * NSEC_PER_SEC));
        return number;
    }
}

int32_t micro_ios_play(int32_t number, float volume, float rate) {
    static _Atomic int32_t last;
    int32_t mine = ++last;
    ask(^{
        AVAudioPCMBuffer *clip = clips[@(number)];
        // Not now is never: a clip does not come late.
        if (!clip || !engine.isRunning) return;
        Stream *stream = streams[0];
        for (Stream *one in streams) {
            if (one->number < stream->number) stream = one;
        }
        [stream->node stop];
        if (![stream->format isEqual:clip.format]) {
            stream->format = clip.format;
            [engine connect:stream->node to:stream->speed format:clip.format];
            [engine connect:stream->speed
                         to:engine.mainMixerNode
                    fromBus:0
                      toBus:[streams indexOfObject:stream]
                     format:clip.format];
        }
        stream->number = mine;
        stream->speed.rate = rate;
        stream->node.volume = volume;
        [stream->node scheduleBuffer:clip
                              atTime:nil
                             options:0
              completionCallbackType:AVAudioPlayerNodeCompletionDataPlayedBack
                   completionHandler:^(AVAudioPlayerNodeCompletionCallbackType type) {
                       ask(^{
                           if (stream->number == mine) stream->number = 0;
                       });
                   }];
        [stream->node play];
    });
    return mine;
}

void micro_ios_stop(int32_t number) {
    ask(^{
        for (Stream *stream in streams) {
            if (stream->number != number) continue;
            stream->number = 0;
            [stream->node stop];
        }
    });
}

void micro_ios_unload(int32_t number) {
    ask(^{
        [clips removeObjectForKey:@(number)];
    });
}

// It owns `track`.
void micro_ios_music(void *track, float volume) {
    ask(^{
        use();
        Music *next = [Music new];
        next->track = track;
        next->volume = volume;
        next->parts = [NSMutableArray array];
        double rate;
        size_t channels;
        if (micro_ios_track_open(track, &rate, &channels)) {
            next->channels = channels;
            next->format = stereo(rate);
        }
        music = next->format ? next : nil;
        play_music();
    });
}

void micro_ios_music_volume(float volume) {
    ask(^{
        if (!music) return;
        music->volume = volume;
        player.volume = volume;
    });
}

void micro_ios_pause_music(bool paused) {
    ask(^{
        if (!music) return;
        music->paused = paused;
        if (paused) return [player pause];
        if (engine.isRunning) [player play];
    });
}

void micro_ios_stop_music(void) {
    ask(^{
        music = nil;
        play_music();
    });
}

// The program is over.
void micro_ios_sound_over(void) {
    ask(^{
        used = NO;
        music = nil;
        [clips removeAllObjects];
        build();
    });
}

// What iOS decodes: a WAV or an MP3. Only one thread has each file.
void *micro_ios_file_open(const char *name, double *rate, size_t *channels) {
    @autoreleasepool {
        NSURL *place = [NSURL fileURLWithFileSystemRepresentation:name isDirectory:NO relativeToURL:nil];
        AVAudioFile *file = [[AVAudioFile alloc] initForReading:place
                                                   commonFormat:AVAudioPCMFormatFloat32
                                                    interleaved:YES
                                                          error:nil];
        if (!file) return NULL;
        *rate = file.processingFormat.sampleRate;
        *channels = file.processingFormat.channelCount;
        return (void *)CFBridgingRetain(file);
    }
}

size_t micro_ios_file_read(void *open, float *samples, size_t frames) {
    @autoreleasepool {
        AVAudioFile *file = (__bridge AVAudioFile *)open;
        AVAudioPCMBuffer *part = [[AVAudioPCMBuffer alloc] initWithPCMFormat:file.processingFormat
                                                               frameCapacity:(AVAudioFrameCount)frames];
        // At the end it has none, and some versions call that an error.
        if (!part || ![file readIntoBuffer:part error:nil]) return 0;
        memcpy(samples, part.floatChannelData[0],
               part.frameLength * file.processingFormat.channelCount * sizeof(float));
        return part.frameLength;
    }
}

void micro_ios_file_rewind(void *open) {
    ((__bridge AVAudioFile *)open).framePosition = 0;
}

void micro_ios_file_close(void *open) {
    CFRelease(open);
}
