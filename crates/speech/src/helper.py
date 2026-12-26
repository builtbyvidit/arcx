"""Runs a speech engine for ArcX.

ArcX sends one line of JSON, this script, and then sound as blocks of 16 kHz mono
16-bit samples: a 4-byte length and the block, ending with length 0. Answers are
JSON lines. No engine here is ever asked for a model by name, only by folder, so
nothing is downloaded.
"""
import json
import os
import struct
import sys

# Libraries print to stdout. Keep the real one for answers and send theirs to stderr.
answers = os.fdopen(os.dup(1), "wb", 0)
os.dup2(2, 1)


def answer(**fields):
    answers.write(json.dumps(fields).encode() + b"\n")


def blocks():
    stream = sys.stdin.buffer
    while True:
        head = stream.read(4)
        if len(head) < 4:
            raise EOFError("ArcX stopped sending sound")
        size = struct.unpack("<I", head)[0]
        if size == 0:
            return
        yield stream.read(size)


def whisper(request):
    answer(status="Loading the model")
    import numpy
    from faster_whisper import WhisperModel

    threads = request["threads"]
    model = WhisperModel(request["model"], device="cpu", compute_type="int8", cpu_threads=threads, local_files_only=True)
    language = request.get("language")
    start = 0.0
    answer(status="Transcribing")
    for block in blocks():
        sound = numpy.frombuffer(block, numpy.int16).astype(numpy.float32) / 32768
        segments, info = model.transcribe(
            sound,
            language=language,
            initial_prompt=request.get("prompt"),
            # A wide search costs more than it gains on a slow processor.
            beam_size=5 if threads >= 4 else 2,
            word_timestamps=True,
            vad_filter=True,
            # Carrying text over makes Whisper repeat itself after a silence.
            condition_on_previous_text=False,
        )
        for segment in segments:
            for i, w in enumerate(segment.words or []):
                text = " " + w.word.lstrip() if i == 0 else w.word
                answer(word=[start + float(w.start), start + float(w.end), text])
            answer(seconds=start + float(segment.end))
        if language is None and info.duration_after_vad > 0:
            language = info.language
            answer(language=language)
        start += len(sound) / 16000
        answer(seconds=start)


def vosk(request):
    answer(status="Loading the model")
    from vosk import KaldiRecognizer, Model, SetLogLevel

    SetLogLevel(-1)
    recognizer = KaldiRecognizer(Model(model_path=request["model"]), 16000)
    recognizer.SetWords(True)

    def tell(result):
        for w in json.loads(result).get("result", []):
            answer(word=[w["start"], w["end"], " " + w["word"]])

    heard = 0
    answer(status="Transcribing")
    for block in blocks():
        for at in range(0, len(block), 16000):
            part = block[at : at + 16000]
            if recognizer.AcceptWaveform(part):
                tell(recognizer.Result())
            heard += len(part)
            if heard % 160000 < 16000:
                answer(seconds=heard / 32000)
    tell(recognizer.FinalResult())


def unpack(request):
    """Checks a downloaded archive and moves the model folder inside it into place."""
    import hashlib
    import shutil
    import zipfile

    digest = hashlib.md5(usedforsecurity=False)
    with open(request["archive"], "rb") as f:
        while part := f.read(1 << 20):
            digest.update(part)
    if digest.hexdigest() != request["md5"]:
        raise ValueError("the downloaded file is damaged or not the one expected")
    work = request["folder"] + ".unpacking"
    shutil.rmtree(work, ignore_errors=True)
    with zipfile.ZipFile(request["archive"]) as z:
        z.extractall(work)
    inside = os.listdir(work)
    top = os.path.join(work, inside[0]) if len(inside) == 1 else work
    os.replace(top, request["folder"])
    shutil.rmtree(work, ignore_errors=True)


def speak(request):
    import wave
    from piper import PiperVoice, SynthesisConfig

    voice = PiperVoice.load(request["model"])
    config = SynthesisConfig(length_scale=voice.config.length_scale / request["rate"])
    with wave.open(request["out"], "wb") as f:
        voice.synthesize_wav(request["text"], f, syn_config=config)


try:
    {"faster-whisper": whisper, "vosk": vosk, "unpack": unpack, "speak": speak}[request["task"]](request)
    answer(done=True)
except MemoryError:
    answer(error="this computer ran out of memory. Choose a smaller model")
except Exception as e:
    answer(error=f"{type(e).__name__}: {e}" if str(e) else type(e).__name__)
