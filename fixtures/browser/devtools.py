"""A page in Chrome, driven by its DevTools protocol on a pipe."""

import base64
import json
import os
import subprocess
import time

from pixels import wrong


class Page:
    """An empty page in the Chrome of this command."""

    def __init__(self, chrome: list[str]) -> None:
        from_us, self._to_chrome = os.pipe()
        from_chrome, to_us = os.pipe()
        # Chrome reads from 3 and writes to 4.
        pipes = f'exec 8<&{from_us} 9>&{to_us}; exec "$@" 3<&8 4>&9 8<&- 9>&-'
        self._browser = subprocess.Popen(
            ["bash", "-c", pipes, "chrome", *chrome, "--remote-debugging-pipe"],
            pass_fds=(from_us, to_us),
        )
        os.close(from_us)
        os.close(to_us)
        self._answers = os.fdopen(from_chrome, "rb")
        self._asked = 0
        self._id = self.tab("about:blank")
        attached = self.ask("Target.attachToTarget", targetId=self._id, flatten=True)
        self.session = attached["sessionId"]

    def ask(self, method: str, session: str | None = None, **params: object) -> dict:
        self._asked += 1
        call = {"id": self._asked, "method": method, "params": params}
        if session:
            call["sessionId"] = session
        os.write(self._to_chrome, json.dumps(call).encode() + b"\0")
        said = b""
        while byte := self._answers.read(1):
            if byte != b"\0":
                said += byte
                continue
            answer = json.loads(said)
            said = b""
            if answer.get("id") == self._asked:
                if "error" in answer:
                    raise SystemExit(f"{method}: {answer['error']}")
                return answer["result"]
        raise SystemExit(f"{method}: Chrome is gone")

    def tab(self, address: str) -> str:
        return self.ask("Target.createTarget", url=address)["targetId"]

    def js(self, code: str, gesture: bool = True) -> object:
        told = self.ask("Runtime.evaluate", self.session, expression=code,
                        awaitPromise=True, returnByValue=True, userGesture=gesture)
        if "exceptionDetails" in told:
            raise SystemExit(f"{code}: {told['exceptionDetails']}")
        return told["result"].get("value")

    def waits(self, what: str, test: str) -> None:
        end = time.monotonic() + 60
        while not self.js(test):
            if time.monotonic() > end:
                raise SystemExit(f"{what}: not in {self.js('document.body.innerText')!r}")
            time.sleep(0.02)

    def screen(self, width: int, height: int, density: int = 1) -> None:
        self.ask("Emulation.setDeviceMetricsOverride", self.session,
                 width=width, height=height, deviceScaleFactor=density, mobile=False)

    def unlike(self, pixels: str) -> list[str]:
        picture = self.ask("Page.captureScreenshot", self.session)["data"]
        return wrong(base64.b64decode(picture), pixels)

    def shows(self, what: str, pixels: str) -> None:
        """Takes the picture again until it is right, as a frame may still come."""
        end = time.monotonic() + 15
        while bad := self.unlike(pixels):
            if time.monotonic() > end:
                raise SystemExit("\n".join([f"{what}:", *bad]))
            time.sleep(0.05)

    def hide(self) -> None:
        """Another tab comes in front."""
        self.ask("Target.activateTarget", targetId=self.tab("about:blank"))
        look = "document.hidden ? go() : setTimeout(look, 5, go)"
        self.js(f"new Promise(function look(go) {{ {look} }})", gesture=False)

    def show(self) -> None:
        self.ask("Target.activateTarget", targetId=self._id)

    def close(self) -> None:
        self.ask("Browser.close")
        self._browser.wait()
