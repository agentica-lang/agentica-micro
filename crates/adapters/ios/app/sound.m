// The sounds of the program: 8 players for the plays of its clips and one for its
// music, in one `AVAudioEngine`. Rust has the samples (`src/sound.rs`).
#import <AVFoundation/AVFoundation.h>
#import <notify.h>
#import <objc/runtime.h>
#import <stdatomic.h>

// `src/app.rs` has the other side.
bool micro_ios_track_open(void *track, double *rate, size_t *channels);
size_t micro_ios_track_fill(void *track, float *samples, size_t frames);
void micro_ios_track_close(void *track);
void micro_ios_clip_taken(void);

enum { STREAMS = 8 };

// The next second or two of the music, which the queue below writes and the
// thread of the output reads: neither ever waits for the other. The counts of
// frames go on past the end of the room and past 32 bits.
typedef struct {
    _Atomic uint32_t written, heard, missed;
    _Atomic bool paused, over;
    uint32_t room;
    float *sides[2];
} Ring;

// On the thread of the output: it only copies.
static void hear_ring(Ring *ring, BOOL *silent, uint32_t frames, AudioBufferList *out) {
    uint32_t heard = atomic_load_explicit(&ring->heard, memory_order_relaxed);
    bool over = atomic_load_explicit(&ring->over, memory_order_acquire);
    uint32_t ready = atomic_load_explicit(&ring->written, memory_order_acquire) - heard;
    bool paused = atomic_load_explicit(&ring->paused, memory_order_relaxed);
    uint32_t count = paused ? 0 : MIN(ready, frames);
    uint32_t at = heard & (ring->room - 1), first = MIN(count, ring->room - at);
    for (uint32_t side = 0; side < out->mNumberBuffers; side++) {
        float *to = out->mBuffers[side].mData, *from = ring->sides[side & 1];
        memcpy(to, from + at, first * sizeof(float));
        memcpy(to + first, from, (count - first) * sizeof(float));
        memset(to + count, 0, (frames - count) * sizeof(float));
    }
    atomic_store_explicit(&ring->heard, heard + count, memory_order_release);
    if (!paused && !over && count < frames) {
        atomic_fetch_add_explicit(&ring->missed, frames - count, memory_order_relaxed);
    }
    *silent = count == 0;
}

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
    Ring ring;
}
@end

@implementation Music
- (void)dealloc {
    micro_ios_track_close(track);
    free(ring.sides[0]);
    free(ring.sides[1]);
}
@end

// Only the blocks of `ask` use these.
static NSMutableDictionary<NSNumber *, AVAudioPCMBuffer *> *clips;
static Music *music;
// Nothing sounds without one, and the program goes on.
static AVAudioEngine *engine;
static NSArray<Stream *> *streams;
static AVAudioSourceNode *player;
static dispatch_source_t feeder;
static BOOL used, hidden;
// Whether the engine played a clip since it started.
static BOOL sounded;
// How often there was no engine in the end, and when a sound may try again.
static int failures;
static dispatch_time_t again;
// The number of the newest play.
static _Atomic int32_t newest;

static void say(const char *what, NSString *why) {
    fprintf(stderr, "ios: %s: %s\n", what, why.UTF8String);
}

// One after another, on a queue of the sounds alone: neither the program nor the
// main thread waits for it. AVFAudio throws where it cannot go on, as when the
// output went away in between.
static dispatch_queue_t sounds(void) {
    static dispatch_queue_t queue;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        queue = dispatch_queue_create("sounds", dispatch_queue_attr_make_with_autorelease_frequency(
                                                    DISPATCH_QUEUE_SERIAL, DISPATCH_AUTORELEASE_FREQUENCY_WORK_ITEM));
    });
    return queue;
}

static BOOL attempt(dispatch_block_t step) {
    @try {
        step();
        return YES;
    } @catch (NSException *wrong) {
        say("a sound is lost", wrong.reason);
        return NO;
    }
}

#if TARGET_OS_SIMULATOR
// For the check: AVFAudio throws once in each call that MICRO_SOUND_FAULTS names.
static void fault(NSString *call) {
    static NSMutableArray<NSString *> *left;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        const char *names = getenv("MICRO_SOUND_FAULTS");
        left = [[@(names ?: "") componentsSeparatedByString:@","] mutableCopy];
    });
    if (![left containsObject:call]) return;
    [left removeObject:call];
    [NSException raise:NSGenericException format:@"%@, for the check", call];
}
#else
#define fault(call)
#endif

static void ask(dispatch_block_t step) {
    dispatch_async(sounds(), ^{
        attempt(step);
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

static void drop_music(void) {
    if (feeder) dispatch_source_cancel(feeder);
    feeder = nil;
    // It is silent also when its node stays.
    if (music) atomic_store(&music->ring.paused, true);
    AVAudioSourceNode *old = player;
    player = nil;
    music = nil;
    if (!old) return;
    attempt(^{
        fault(@"detach");
        [engine detachNode:old];
    });
}

// Fills the room that the music has, and ends the music once all of it sounded.
static void feed(void) {
    if (!music) return;
    Ring *ring = &music->ring;
    uint32_t missed = atomic_exchange(&ring->missed, 0);
    if (missed) fprintf(stderr, "ios: the music came late by %u frames\n", missed);
    uint32_t written = atomic_load(&ring->written), left = ring->room - (written - atomic_load(&ring->heard));
    if (atomic_load(&ring->over)) {
        if (left == ring->room) drop_music();
        return;
    }
    if (left == 0) return;
    size_t channels = music->channels;
    NSMutableData *samples = [NSMutableData dataWithLength:left * channels * sizeof(float)];
    const float *in = samples.bytes;
    size_t filled = micro_ios_track_fill(music->track, samples.mutableBytes, left);
    for (size_t side = 0; side < 2; side++) {
        const float *from = in + (side < channels ? side : 0);
        for (size_t at = 0; at < filled; at++) {
            ring->sides[side][(written + at) & (ring->room - 1)] = from[at * channels];
        }
    }
    atomic_store(&ring->written, written + (uint32_t)filled);
    if (filled < left) atomic_store(&ring->over, true);
}

// Gives the music to the engine, if there are both. There is none when that fails.
static void seat(AVAudioEngine *to) {
    if (!to || !music) return;
    Ring *ring = &music->ring;
    BOOL seated = attempt(^{
        player = [[AVAudioSourceNode alloc]
            initWithFormat:music->format
               renderBlock:^OSStatus(BOOL *silent, const AudioTimeStamp *when, AVAudioFrameCount frames,
                                     AudioBufferList *out) {
                   hear_ring(ring, silent, frames, out);
                   return noErr;
               }];
        // The block has no count of it, and the node may outlive it here.
        objc_setAssociatedObject(player, &feeder, music, OBJC_ASSOCIATION_RETAIN);
        [to attachNode:player];
        [to connect:player to:to.mainMixerNode fromBus:0 toBus:STREAMS format:music->format];
        player.volume = music->volume;
    });
    if (!seated) drop_music();
}

static void start_music(Music *next) {
    drop_music();
    music = next;
    feed();
    seat(engine);
    if (!music) return;
    feeder = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, sounds());
    dispatch_source_set_timer(feeder, DISPATCH_TIME_NOW, NSEC_PER_SEC / 10, NSEC_PER_SEC / 20);
    dispatch_source_set_event_handler(feeder, ^{
        attempt(^{
            feed();
        });
    });
    dispatch_resume(feeder);
}

#if TARGET_OS_SIMULATOR
// For the check: what the output got, as one channel, for the file that
// MICRO_SOUND_TAP names, and where in it the output had lost time before. A tap of
// AVFAudio has silence there, as if the sound had a gap.
enum { HEARD = 48000 * 300, LATES = 1000 };
static float *heard;
static uint32_t lates[LATES];
static _Atomic uint32_t heard_count, late_count;

static OSStatus record(void *context, AudioUnitRenderActionFlags *flags, const AudioTimeStamp *when, UInt32 bus,
                       UInt32 frames, AudioBufferList *data) {
    static double next;
    uint32_t count = atomic_load(&heard_count), late = atomic_load(&late_count);
    if (bus != 0 || !(*flags & kAudioUnitRenderAction_PostRender) || count + frames > HEARD) return noErr;
    if (when->mSampleTime != next && late < LATES) {
        lates[late] = count;
        atomic_store(&late_count, late + 1);
    }
    next = when->mSampleTime + frames;
    bool silent = *flags & kAudioUnitRenderAction_OutputIsSilence;
    for (UInt32 at = 0; at < frames; at++) {
        float sum = 0;
        for (UInt32 side = 0; side < data->mNumberBuffers && !silent; side++) {
            sum += ((const float *)data->mBuffers[side].mData)[at];
        }
        heard[count + at] = sum / data->mNumberBuffers;
    }
    atomic_store(&heard_count, count + frames);
    return noErr;
}

static void tap(AVAudioEngine *made) {
    static dispatch_source_t writer;
    const char *name = getenv("MICRO_SOUND_TAP");
    if (!name) return;
    if (!heard) heard = calloc(HEARD, sizeof(float));
    AudioUnitAddRenderNotify(made.outputNode.audioUnit, record, NULL);
    if (writer) return;
    FILE *file = fopen(name, "wb");
    __block uint32_t written = 0, said = 0;
    writer = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, dispatch_get_global_queue(QOS_CLASS_UTILITY, 0));
    dispatch_source_set_timer(writer, DISPATCH_TIME_NOW, NSEC_PER_SEC / 10, 0);
    dispatch_source_set_event_handler(writer, ^{
        uint32_t count = atomic_load(&heard_count);
        fwrite(heard + written, sizeof(float), count - written, file);
        fflush(file);
        written = count;
        for (; said < atomic_load(&late_count); said++) {
            fprintf(stderr, "ios: the output was late at %u\n", lates[said]);
        }
    });
    dispatch_resume(writer);
}
#endif

static void make(void) {
    NSError *error = nil;
    AVAudioSession *session = AVAudioSession.sharedInstance;
    if (![session setCategory:AVAudioSessionCategoryAmbient error:&error] ||
        ![session setActive:YES error:&error]) {
        return say("no sound for now", error.localizedDescription);
    }
    AVAudioEngine *made = [AVAudioEngine new];
    fault(@"build");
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
    // It is made, and connected to the output, when it is first asked for.
    made.mainMixerNode.outputVolume = 1;
#if TARGET_OS_SIMULATOR
    tap(made);
#endif
    // Before the start, or the music would have a silence in it.
    seat(made);
    if (![made startAndReturnError:&error]) return say("no sound for now", error.localizedDescription);
    engine = made;
    streams = all;
    fprintf(stderr, "ios: the sound starts\n");
#if TARGET_OS_SIMULATOR
    // Before it runs, this is another one.
    fprintf(stderr, "ios: the output has %.0f Hz\n", [made.outputNode inputFormatForBus:0].sampleRate);
#endif
}

// A new engine, as the old one is of no use after an interruption, for another
// output, or when the media services started again. The plays of clips are over,
// and the music goes on from its place.
static void build(void) {
    AVAudioEngine *old = engine;
    engine = nil;
    streams = nil;
    player = nil;
    sounded = NO;
    if (old) {
        attempt(^{
            fault(@"stop");
            [old stop];
        });
    }
    if (!used || hidden) return;
    attempt(^{
        make();
    });
    if (!engine) player = nil;
    failures = engine ? 0 : failures + 1;
    again = dispatch_time(DISPATCH_TIME_NOW, failures > 1 ? 2 * NSEC_PER_SEC : 0);
}

static void hear(NSString *name, void (^change)(NSNotification *note)) {
    [NSNotificationCenter.defaultCenter addObserverForName:name object:nil queue:nil usingBlock:change];
}

// Makes the engine if there is none: after a failure at once, and then every 2
// seconds at most. A program without `Sound` has no session of audio.
static void use(void) {
    if (engine) return;
    used = YES;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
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
    if (!hidden && dispatch_time(DISPATCH_TIME_NOW, 0) >= again) build();
}

// The app went to the background, or is active again: also after a call, when
// only iOS stopped the engine. Each player stands still too, or it loses what it
// has of its part when the engine starts again.
void micro_ios_sound_hide(bool hide) {
    ask(^{
        hidden = hide;
        if (!used) return;
        if (hide) {
            attempt(^{
                for (Stream *stream in streams) [stream->node pause];
            });
            return [engine pause];
        }
        if (engine.isRunning) return;
        __block BOOL runs = NO;
        attempt(^{
            runs = [engine startAndReturnError:nil];
        });
        if (!runs) return build();
        sounded = NO;
        for (Stream *stream in streams) {
            if (stream->number) [stream->node play];
        }
    });
}

// 0 when it cannot play them. It does not wait for the engine.
int32_t micro_ios_clip(const float *samples, size_t frames, size_t channels, double rate) {
    static _Atomic int32_t last;
    @autoreleasepool {
        __block AVAudioPCMBuffer *clip = nil;
        attempt(^{
            AVAudioFormat *format = stereo(rate);
            if (format) clip = buffer(format, samples, frames, channels);
        });
        if (!clip) return 0;
        int32_t number = ++last;
        ask(^{
            if (!clips) clips = [NSMutableDictionary dictionary];
            clips[@(number)] = clip;
            micro_ios_clip_taken();
            use();
        });
        return number;
    }
}

// Late is never, but for the newest play while the engine starts.
static BOOL too_late(int32_t play, dispatch_time_t due) {
    if (dispatch_time(DISPATCH_TIME_NOW, 0) <= due || (!sounded && play == newest)) return NO;
    fprintf(stderr, "ios: a play came too late\n");
    return YES;
}

int32_t micro_ios_play(int32_t number, float volume, float rate) {
    int32_t mine = ++newest;
    dispatch_time_t due = dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC / 4);
    ask(^{
        if (too_late(mine, due)) return;
        use();
        AVAudioPCMBuffer *clip = clips[@(number)];
        if (!clip || !engine.isRunning || too_late(mine, due)) return;
        Stream *stream = streams[0];
        for (Stream *one in streams) {
            if (one->number < stream->number) stream = one;
        }
        stream->number = 0;
        [stream->node stop];
        if (![stream->format isEqual:clip.format]) {
            stream->format = nil;
            [engine connect:stream->node to:stream->speed format:clip.format];
            [engine connect:stream->speed
                         to:engine.mainMixerNode
                    fromBus:0
                      toBus:[streams indexOfObject:stream]
                     format:clip.format];
            stream->format = clip.format;
        }
        stream->speed.rate = rate;
        stream->node.volume = volume;
        // The node has the block, and the stream the node.
        __weak Stream *weak = stream;
        [stream->node scheduleBuffer:clip
                              atTime:nil
                             options:0
              completionCallbackType:AVAudioPlayerNodeCompletionDataPlayedBack
                   completionHandler:^(AVAudioPlayerNodeCompletionCallbackType type) {
                       ask(^{
                           Stream *over = weak;
                           if (over && over->number == mine) over->number = 0;
                       });
                   }];
        [stream->node play];
        stream->number = mine;
        sounded = YES;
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
        Music *next = [Music new];
        next->track = track;
        next->volume = volume;
        use();
        double rate;
        if (!micro_ios_track_open(track, &rate, &next->channels)) return drop_music();
        next->format = stereo(rate);
        Ring *ring = &next->ring;
        for (ring->room = 1; ring->room < rate; ring->room *= 2) {}
        for (int side = 0; side < 2; side++) {
            ring->sides[side] = calloc(ring->room, sizeof(float));
            if (!ring->sides[side]) return drop_music();
        }
        start_music(next);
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
        atomic_store(&music->ring.paused, paused);
    });
}

void micro_ios_stop_music(void) {
    ask(^{
        drop_music();
    });
}

// The program is over.
void micro_ios_sound_over(void) {
    ask(^{
        used = NO;
        drop_music();
        [clips removeAllObjects];
        build();
    });
}

// What iOS decodes: a WAV or an MP3. Only one thread has each file. Rust calls
// these, so nothing may be thrown out of them.
void *micro_ios_file_open(const char *name, double *rate, size_t *channels) {
    __block void *open = NULL;
    @autoreleasepool {
        attempt(^{
            NSURL *place = [NSURL fileURLWithFileSystemRepresentation:name isDirectory:NO relativeToURL:nil];
            AVAudioFile *file = [[AVAudioFile alloc] initForReading:place
                                                       commonFormat:AVAudioPCMFormatFloat32
                                                        interleaved:YES
                                                              error:nil];
            if (!file) return;
            *rate = file.processingFormat.sampleRate;
            *channels = file.processingFormat.channelCount;
            open = (void *)CFBridgingRetain(file);
        });
    }
    return open;
}

size_t micro_ios_file_read(void *open, float *samples, size_t frames) {
    __block size_t count = 0;
    @autoreleasepool {
        attempt(^{
            AVAudioFile *file = (__bridge AVAudioFile *)open;
            AVAudioPCMBuffer *part = [[AVAudioPCMBuffer alloc] initWithPCMFormat:file.processingFormat
                                                                   frameCapacity:(AVAudioFrameCount)frames];
            // At the end it has none, and some versions call that an error.
            if (!part || ![file readIntoBuffer:part error:nil]) return;
            memcpy(samples, part.floatChannelData[0],
                   part.frameLength * file.processingFormat.channelCount * sizeof(float));
            count = part.frameLength;
        });
    }
    return count;
}

bool micro_ios_file_rewind(void *open) {
    return attempt(^{
        ((__bridge AVAudioFile *)open).framePosition = 0;
    });
}

void micro_ios_file_close(void *open) {
    CFRelease(open);
}
