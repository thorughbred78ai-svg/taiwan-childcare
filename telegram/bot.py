#!/usr/bin/env python3
"""Example Telegram bot for taiwan-childcare (unofficial).

Token only from TELEGRAM_BOT_TOKEN env; chat whitelist from
TELEGRAM_ALLOWED_CHAT_IDS (comma-separated). Stdlib only.
"""
import json
import os
import urllib.parse
import urllib.request

API = os.environ.get("CHILDCARE_API", "http://127.0.0.1:8934")
TOKEN = os.environ.get("TELEGRAM_BOT_TOKEN", "")
ALLOWED = {x.strip() for x in os.environ.get("TELEGRAM_ALLOWED_CHAT_IDS", "").split(",") if x.strip()}
DISCLAIMER = "未查得裁罰紀錄不代表安全；核定名額非即時空缺。非官方資料，以主管機關公告為準。"


def http_json(url):
    with urllib.request.urlopen(url, timeout=20) as r:
        return json.loads(r.read())


def format_items(items):
    lines = []
    for i in items[:10]:
        fee = f"NT${i['monthly_fee']}/月" if i.get("monthly_fee") else "費用未提供"
        pen = f"裁罰{i['penalty_count']}筆" if i.get("penalty_count") else "未查得裁罰紀錄"
        lines.append(f"{i['name']}（{i['city']}{i['town']}）{fee} 核定{i.get('capacity') or '?'}人 {pen}")
    return "\n".join(lines) or "查無資料（不代表不存在或安全）"


def handle(text):
    parts = text.strip().split(maxsplit=1)
    cmd = parts[0].lower() if parts else ""
    arg = parts[1] if len(parts) > 1 else ""
    if cmd == "/search" and arg:
        q = urllib.parse.urlencode({"q": arg, "limit": 10})
        return format_items(http_json(f"{API}/api/institutions?{q}")["items"]) + "\n" + DISCLAIMER
    if cmd == "/city" and arg:
        q = urllib.parse.urlencode({"city": arg, "limit": 10})
        return format_items(http_json(f"{API}/api/institutions?{q}")["items"]) + "\n" + DISCLAIMER
    if cmd == "/subsidy":
        return "育兒津貼 5,000/6,000/7,000 元；準公共托育補助 13,000 元起；準公共幼兒園家長月繳上限 3,000 元起（第1名）。\n" + DISCLAIMER
    return "指令：/search <關鍵字>、/city <縣市>、/subsidy"


def main():
    if not TOKEN:
        raise SystemExit("TELEGRAM_BOT_TOKEN not set")
    offset = 0
    while True:
        url = f"https://api.telegram.org/bot{TOKEN}/getUpdates?timeout=30&offset={offset}"
        for upd in http_json(url).get("result", []):
            offset = upd["update_id"] + 1
            msg = upd.get("message") or {}
            chat_id = str((msg.get("chat") or {}).get("id", ""))
            if ALLOWED and chat_id not in ALLOWED:
                continue
            reply = handle(msg.get("text", ""))
            data = urllib.parse.urlencode({"chat_id": chat_id, "text": reply}).encode()
            urllib.request.urlopen(f"https://api.telegram.org/bot{TOKEN}/sendMessage", data=data, timeout=20)


if __name__ == "__main__":
    main()
