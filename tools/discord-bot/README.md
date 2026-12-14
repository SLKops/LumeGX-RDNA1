# Bot do Discord do LumeGX

1. Developer Portal → seu app → **Bot** → **Reset Token** e copie o token (nunca cole em chat nem no git).
2. Convide o bot (com permissão de administrador, só para o /setup):
   https://discord.com/oauth2/authorize?client_id=1529570866201886952&scope=bot+applications.commands&permissions=8
3. Instale e rode:
   ```powershell
   pip install discord.py
   $env:DISCORD_TOKEN = "cole-o-token-aqui"
   python tools\discord-bot\bot.py
   ```
4. No servidor, digite `/setup` (admin). Depois, qualquer um usa `/bug`.

Comandos: `/setup` cria cargos (Dev, Tester, Membro), categorias, canais e fixa boas-vindas e regras. `/bug` abre um formulário e posta o relato em #bugs com uma thread.
