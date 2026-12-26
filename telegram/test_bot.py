import os
os.environ.setdefault("TELEGRAM_BOT_TOKEN", "test-only-not-a-real-token")
import bot

def test_format_disclaimer_terms():
    out = bot.format_items([{"name": "甲幼兒園", "city": "桃園市", "town": "中壢區",
                             "monthly_fee": 3000, "capacity": 120, "penalty_count": 0}])
    assert "未查得裁罰紀錄" in out
    assert "安全" not in out.split("未查得裁罰紀錄")[0]

def test_help():
    assert "/search" in bot.handle("/help")

def test_subsidy():
    assert "13,000" in bot.handle("/subsidy")
