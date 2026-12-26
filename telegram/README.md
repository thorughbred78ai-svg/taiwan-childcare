# Telegram example — taiwan-childcare

Example bot (not connected by default). Token comes only from the environment;
never commit a token. Only whitelisted chat IDs may query.

```bash
export TELEGRAM_BOT_TOKEN=...        # from your own BotFather bot
export TELEGRAM_ALLOWED_CHAT_IDS=123456789
python3 telegram/bot.py
```

Commands: `/search <keyword>`, `/city <city>`, `/subsidy`, `/help`.
Replies always carry the disclaimer: no penalty record found is not proof of
safety, and approved capacity is not live vacancy.
