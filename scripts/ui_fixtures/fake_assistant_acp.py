#!/usr/bin/env python3
"""A deterministic ACP v1 harness for OR GUI tests.

It speaks the same newline-delimited JSON-RPC surface as the real harnesses and
records every configuration/prompt request next to itself, so the GUI scenario
can prove which model and reasoning value actually reached the backend without
calling a model provider.
"""
import json
import os
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
LOG = HERE / "fake-assistant-acp.log"

MODEL_FLASH = '["deepseek-fixture","deepseek-v4.1-flash"]'
MODEL_PRO = '["deepseek-fixture","deepseek-v4.1-pro"]'
MODEL_LITE = '["deepseek-fixture","deepseek-v4.1-lite"]'
MODEL_LONG = '["deepseek-fixture","deepseek-v4.1-flash-extended-preview-2026"]'

MODELS = [
    {"value": MODEL_FLASH, "name": "DeepSeek V4.1 Flash"},
    {"value": MODEL_PRO, "name": "DeepSeek V4.1 Pro"},
    {"value": MODEL_LITE, "name": "DeepSeek V4.1 Lite"},
    {"value": MODEL_LONG, "name": "DeepSeek V4.1 Flash Extended Preview 2026"},
]


def log(entry):
    entry = dict(entry, pid=os.getpid())
    with LOG.open("a", encoding="utf-8") as stream:
        stream.write(json.dumps(entry) + "\n")


def reasoning_options(model):
    if model == MODEL_LITE:
        return None
    if model == MODEL_PRO:
        values = [("low", "Low"), ("high", "High")]
        current = "low"
    else:
        values = [("low", "Low"), ("medium", "Medium"), ("high", "High")]
        current = "medium"
    return {
        "id": "reasoning_effort",
        "name": "Reasoning effort",
        "category": "thought_level",
        "type": "select",
        "currentValue": current,
        "options": [{"value": value, "name": name} for value, name in values],
    }


def config_options(model, reasoning=None):
    options = [
        {
            "id": "model",
            "name": "Model",
            "category": "model",
            "type": "select",
            "currentValue": model,
            "options": [
                {
                    "group": "deepseek-fixture",
                    "name": "DeepSeek",
                    "options": MODELS,
                }
            ],
        }
    ]
    reasoning_option = reasoning_options(model)
    if reasoning_option is not None:
        if reasoning is not None:
            allowed = {item["value"] for item in reasoning_option["options"]}
            if reasoning in allowed:
                reasoning_option["currentValue"] = reasoning
        options.append(reasoning_option)
    return options


class Session:
    def __init__(self, session_id):
        self.id = session_id
        self.model = MODEL_FLASH
        self.reasoning = "medium"
        self.turns = 0

    def options(self):
        return config_options(self.model, self.reasoning)


SESSIONS = {}
NEXT_SESSION = [1]
NEXT_ID = [1000]


def write(message):
    sys.stdout.write(json.dumps(message) + "\n")
    sys.stdout.flush()


def respond(request_id, result):
    write({"jsonrpc": "2.0", "id": request_id, "result": result})


def error(request_id, message, code=-32602):
    write({"jsonrpc": "2.0", "id": request_id, "error": {"code": code, "message": message}})


def notify(method, params):
    write({"jsonrpc": "2.0", "method": method, "params": params})


def handle(request):
    method = request.get("method")
    params = request.get("params") or {}
    request_id = request.get("id")
    if method == "initialize":
        respond(
            request_id,
            {
                "protocolVersion": 1,
                "agentInfo": {"name": "OR Fake ACP", "version": "1.0"},
                "agentCapabilities": {
                    "promptCapabilities": {"image": False, "audio": False},
                    "sessionCapabilities": {"close": {}},
                },
                "authMethods": [],
            },
        )
        return
    if method == "session/new":
        session_id = f"fake-session-{NEXT_SESSION[0]}"
        NEXT_SESSION[0] += 1
        session = Session(session_id)
        SESSIONS[session_id] = session
        log({"type": "session/new", "session_id": session_id, "config": session.options()})
        respond(request_id, {"sessionId": session_id, "configOptions": session.options()})
        return
    if method == "session/set_config_option":
        session = SESSIONS.get(params.get("sessionId"))
        if session is None:
            error(request_id, "unknown session")
            return
        config_id = params.get("configId")
        value = params.get("value")
        log(
            {
                "type": "config",
                "session_id": session.id,
                "config_id": config_id,
                "value": value,
            }
        )
        if config_id == "model":
            allowed = {item["value"] for item in MODELS}
            if value not in allowed:
                error(request_id, f"unknown model: {value}")
                return
            session.model = value
            reasoning_option = reasoning_options(value)
            session.reasoning = (
                reasoning_option["currentValue"] if reasoning_option else ""
            )
        elif config_id == "reasoning_effort":
            option = reasoning_options(session.model)
            allowed = {item["value"] for item in option["options"]} if option else set()
            if value not in allowed:
                error(request_id, f"unknown reasoning effort: {value}")
                return
            session.reasoning = value
        else:
            error(request_id, f"unknown config option: {config_id}")
            return
        respond(request_id, {"configOptions": session.options()})
        return
    if method == "session/prompt":
        session = SESSIONS.get(params.get("sessionId"))
        if session is None:
            error(request_id, "unknown session")
            return
        prompt = params.get("prompt") or []
        text = "".join(
            item.get("text", "") for item in prompt if isinstance(item, dict)
        )
        session.turns += 1
        turn = session.turns
        log(
            {
                "type": "prompt",
                "session_id": session.id,
                "turn": turn,
                "model": session.model,
                "reasoning": session.reasoning,
                "text": text,
            }
        )
        message_id = f"answer-{turn}"
        # Emit the answer in several deltas under one messageId: the UI must
        # join them back into one paragraph, not draw each fragment separately.
        for fragment in ("RE", "AD", "Y"):
            notify(
                "session/update",
                {
                    "sessionId": session.id,
                    "update": {
                        "sessionUpdate": "agent_message_chunk",
                        "messageId": message_id,
                        "content": {"type": "text", "text": fragment},
                    },
                },
            )
        used = 512 * turn
        notify(
            "session/update",
            {
                "sessionId": session.id,
                "update": {
                    "sessionUpdate": "usage_update",
                    "used": used,
                    "size": 100000,
                },
            },
        )
        input_tokens = 100 + (turn - 1) * 60
        output_tokens = 20 + (turn - 1) * 15
        thought_tokens = 10 + (turn - 1) * 5
        cached_read = 5 + (turn - 1) * 3
        total = input_tokens + output_tokens
        respond(
            request_id,
            {
                "stopReason": "end_turn",
                "usage": {
                    "inputTokens": input_tokens,
                    "outputTokens": output_tokens,
                    "totalTokens": total,
                    "thoughtTokens": thought_tokens,
                    "cachedReadTokens": cached_read,
                },
            },
        )
        return
    if method == "session/close":
        SESSIONS.pop(params.get("sessionId"), None)
        respond(request_id, {})
        return
    if method == "session/cancel":
        return
    if request_id is not None:
        error(request_id, f"unsupported method: {method}", code=-32601)


def main():
    log({"type": "started", "argv": sys.argv})
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        try:
            request = json.loads(line)
        except json.JSONDecodeError:
            continue
        try:
            handle(request)
        except Exception as failure:  # keep the harness alive and visible
            log({"type": "error", "error": repr(failure), "request": request})
            if request.get("id") is not None:
                error(request["id"], str(failure), code=-32603)


if __name__ == "__main__":
    main()
