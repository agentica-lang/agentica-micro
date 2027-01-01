# `Sound` in a page. First what fails and the limit of the clips, before the
# user does anything, and then what each key of `sound.py` asks for.
import {Canvas, Event} from "../../boards/android/canvas"
import {Sound} from "../../boards/android/sound"

host module Link
  resource Peer


  def start(args: List[String], room: Int) -> Result[Peer]
  def parent() -> Optional[Peer]
  def recv(peer: Peer, timeout_ms: Int) -> Result[String]
end

# These fail one by one. The program goes on, and so does its music.
def refused() -> Void
  for name in ["none.wav", "broken.wav", "empty.wav", "over.wav", "long.wav"]
    task = Task.spawn do _ = Sound.load("sounds/#{name}") end
    wait(task)
  end
  for name in ["none.ogg", "over.ogg"]
    task = Task.spawn do Sound.play_music("sounds/#{name}", 1.0, true) end
    wait(task)
  end
end

def wait(task: Task[Void]) -> Void
  while task.alive?
    Task.sleep(1)
  end
end

# The other tasks go on while a clip comes.
def many() -> List[Sound.Clip]
  tasks = (1..15).to_a.map do |_| Task.spawn do Sound.load("sounds/theme.ogg") end end
  clips = tasks.map do |task| Task.await(task) end
  clips = clips.push(Sound.load("sounds/limit.wav"))
  puts("#{clips.length} clips")
  more = Task.spawn do _ = Sound.load("sounds/theme.ogg") end
  wait(more)
  clips
end

def child() -> Void
  peer = Link.start([], 1000).unwrap!
  case Link.recv(peer, 30000)
    ok(text) -> puts(text)
    error(e) -> puts(e.message.split("\n")[0])
  end
end

def main() -> Void
  case Link.parent()
    some(_) -> Sound.stop_music()
    none ->
      child()
      music("theme.ogg", 1.0)
      Sound.play_music("sounds/two.wav", 0.5, false)
      refused()
      _ = many()
      Task.sleep(0)
      cancelled()
      play()
  end
end

def music(name: String, volume: Float) -> Void
  Sound.play_music("sounds/#{name}", volume, true)
end

# A load that is cancelled while its clip comes.
def cancelled() -> Void
  task = Task.spawn do _ = Sound.load("sounds/theme.ogg") end
  Task.sleep(0)
  Task.cancel(task)
end

def play() -> Void
  clip = Sound.load("sounds/limit.wav")
  for _ in 0...12
    Sound.play(clip, 1.0, 1.5)
  end
  Canvas.clear(0xFF203040)
  Canvas.present()
  puts("ready")
  last = 0
  while true
    Canvas.wait(60000)
    case Canvas.event()
      Event.Text(key) ->
        case key
          "h" -> Sound.pause_music()
          "r" -> Sound.resume_music()
          "s" -> Sound.stop_music()
          "v" -> Sound.music_volume(1.0)
          "o" -> music("theme.ogg", 0.5)
          "m" -> music("theme.mp3", 0.5)
          "w" -> music("theme.wav", 0.5)
          "b" -> music("broken.wav", 0.5)
          "q" ->
            tasks = ["theme.ogg", "theme.mp3"].map do |name| Task.spawn do music(name, 0.5) end end
            for task in tasks
              Task.await(task)
            end
          "8" ->
            for n in 0...8
              last = Sound.play(clip, 0.1, 0.5 + n.to_f / 20.0)
            end
          "9" -> last = Sound.play(clip, 0.1, 2.0)
          "x" ->
            for stream in [last, last, 1, 2147483647]
              Sound.stop(stream)
            end
          "f" ->
            mp3 = Sound.load("sounds/theme.mp3")
            ogg = Sound.load("sounds/theme.ogg")
            Sound.play(mp3, 0.5, 0.5)
            Sound.play(ogg, 0.5, 0.5)
            Task.sleep(2000)
          "d" -> clip = Sound.load("sounds/limit.wav")
          "e" -> break
          _ -> puts("no #{key}")
        end
        puts(key)
      _ -> Task.sleep(0)
    end
  end
  Sound.play(clip, 1.0, 1.0)
end
