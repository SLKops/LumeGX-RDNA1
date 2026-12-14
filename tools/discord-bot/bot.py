"""Bot do servidor LumeGX: monta canais, cargos e mensagens fixas.

Uso: defina DISCORD_TOKEN no ambiente e rode `python bot.py`.
No servidor, um administrador digita /setup uma vez.
"""
import os

import discord
from discord import app_commands

ESTRUTURA = {
    "📢 INFORMAÇÕES": ["boas-vindas", "regras", "anúncios", "releases"],
    "💬 COMUNIDADE": ["geral", "prints-e-videos", "off-topic"],
    "🛠️ SUPORTE": ["ajuda", "bugs", "desempenho"],
    "⚙️ DESENVOLVIMENTO": ["devlog", "testes", "ideias"],
}

CARGOS = [("Dev", discord.Color.orange()), ("Tester", discord.Color.blue()), ("Membro", discord.Color.light_grey())]

BOAS_VINDAS = (
    "# Bem-vindo ao LumeGX\n"
    "Comunidade do porte nativo para PC focado em GPUs AMD RDNA 1 (RX 5700 XT e parecidas).\n\n"
    "Leia as **#regras**, peça ajuda em **#ajuda** e reporte problemas em **#bugs** com `/bug`."
)

REGRAS = (
    "# Regras\n"
    "1. Respeito com todo mundo.\n"
    "2. **Proibido** compartilhar arquivos, links ou builds do jogo original, chaves ou conteúdo pirata.\n"
    "3. Bugs vão em #bugs usando `/bug`, com o máximo de detalhe.\n"
    "4. Sem spam, sem divulgação sem permissão.\n"
    "5. Decisões da staff são finais."
)

intents = discord.Intents.default()
client = discord.Client(intents=intents)
tree = app_commands.CommandTree(client)


@tree.command(name="setup", description="Cria canais, cargos e mensagens do LumeGX")
@app_commands.default_permissions(administrator=True)
async def setup(interaction: discord.Interaction):
    await interaction.response.defer(ephemeral=True)
    guild = interaction.guild

    for nome, cor in CARGOS:
        if not discord.utils.get(guild.roles, name=nome):
            await guild.create_role(name=nome, color=cor, mentionable=True)

    somente_leitura = {
        guild.default_role: discord.PermissionOverwrite(send_messages=False),
        guild.me: discord.PermissionOverwrite(send_messages=True),
    }
    for categoria, canais in ESTRUTURA.items():
        cat = discord.utils.get(guild.categories, name=categoria)
        if not cat:
            ow = somente_leitura if categoria.startswith("📢") else {}
            cat = await guild.create_category(categoria, overwrites=ow)
        for canal in canais:
            if not discord.utils.get(cat.text_channels, name=canal):
                await guild.create_text_channel(canal, category=cat)

    for canal, texto in (("boas-vindas", BOAS_VINDAS), ("regras", REGRAS)):
        ch = discord.utils.get(guild.text_channels, name=canal)
        msg = await ch.send(texto)
        await msg.pin()

    await interaction.followup.send("Servidor montado.", ephemeral=True)


class BugModal(discord.ui.Modal, title="Reportar bug"):
    resumo = discord.ui.TextInput(label="O que aconteceu?", max_length=100)
    passos = discord.ui.TextInput(label="Como reproduzir", style=discord.TextStyle.paragraph)
    pc = discord.ui.TextInput(label="GPU / CPU / driver", placeholder="RX 5700 XT, i3-10105, 24.x")
    versao = discord.ui.TextInput(label="Versão do LumeGX", placeholder="1.0.6")
    log = discord.ui.TextInput(label="Erro ou log (opcional)", style=discord.TextStyle.paragraph, required=False)

    async def on_submit(self, interaction: discord.Interaction):
        canal = discord.utils.get(interaction.guild.text_channels, name="bugs")
        embed = discord.Embed(title=f"🐞 {self.resumo}", color=discord.Color.red())
        embed.add_field(name="Reproduzir", value=self.passos.value, inline=False)
        embed.add_field(name="PC", value=self.pc.value)
        embed.add_field(name="Versão", value=self.versao.value)
        if self.log.value:
            embed.add_field(name="Log", value=f"```{self.log.value[:1000]}```", inline=False)
        embed.set_footer(text=f"por {interaction.user}")
        msg = await canal.send(embed=embed)
        await msg.create_thread(name=self.resumo.value[:90])
        await interaction.response.send_message(f"Bug registrado em {canal.mention}.", ephemeral=True)


@tree.command(name="bug", description="Reporta um bug do LumeGX")
async def bug(interaction: discord.Interaction):
    await interaction.response.send_modal(BugModal())


@client.event
async def on_ready():
    await tree.sync()
    print(f"Conectado como {client.user}")


client.run(os.environ["DISCORD_TOKEN"])
