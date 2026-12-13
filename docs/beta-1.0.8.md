# LumeGX 1.0.8-beta.2 · RDNA 1

[Português (Brasil)](#português-brasil) · [English](#english)

## Português (Brasil)

A beta.2 traz para o launcher público o perfil de desenvolvimento do i3-10105 com Radeon RX 5700 XT e 16 GB. A versão estável continua sendo a [1.0.7](https://github.com/gabztoo/LumeGX-RDNA1/releases/tag/v1.0.7).

### Instalação e atualização

1. Baixe **LumeGX-1.0.8-beta.2.zip** e extraia em uma pasta separada. Para trazer seus saves, feche o jogo, copie a instalação antiga e extraia o ZIP sobre a cópia. Guarde a original. A beta é uma instalação manual.
2. Abra **LumeGX Launcher.exe** e confira a versão **1.0.8-beta.2**. Em **Jogo**, selecione a pasta da sua própria cópia do jogo e instale as dependências indicadas. O ZIP não inclui o jogo nem o HelixSR.
3. Para reproduzir o perfil de referência na RX 5700 XT, instale o **HelixSR** pelo launcher. Depois clique em **Qualidade → Perfil de 16 GB · 4 núcleos → Aplicar** e escolha **1920×1080**. Inicie pelo botão **Jogar**. O perfil preserva a resolução de saída. Sem DLSS disponível, ele seleciona FSR Balanceado se o FSR estiver instalado.
4. Em uma pasta nova, o launcher já inicia com o perfil. Uma atualização preserva as opções salvas, inclusive as do F10. Reaplique o perfil após instalar o HelixSR ou importar as opções antigas. Variáveis avançadas personalizadas podem alterar o resultado.

### O que mudou desde a beta.1

- **Menos configurações de pipeline na CPU.** Ao preparar um lote de malhas, a CPU guarda os argumentos e deixa a instalação dos pipelines de cálculo e desenho para a execução do lote. Isso evita até duas configurações antecipadas por registro elegível. Os desenhos imediatos mantêm o caminho anterior. Se alguma geometria desaparecer, desative **Avançado → Adiar pipelines de malhas** e reinicie o jogo.
- **Uma trava para dois objetos.** Quando a lista de comandos precisa guardar o pipeline e sua assinatura de raiz, ela pode registrar os dois sob a mesma trava. Os objetos continuam vivos até o fim do trabalho da GPU. O reuso de buffers de argumentos e a omissão de estados repetidos da beta.1 continuam ativos.
- **Perfil de referência no primeiro uso.** Series S, modo sem bordas, Balanceado, nitidez 0,6, LOD 0,5, texturas um nível abaixo, streaming de 2500 MB, cinco threads de gravação e lotes de 32. O launcher aguarda a preparação dos pipelines no início, o que pode prolongar o carregamento. O limite é de 30 FPS, com geração de quadros desligada. Nas RX 5000, a recomendação de DLSS para 1080p passa de Qualidade para Balanceado.
- **Estabilidade e iluminação preservadas.** A versão mantém a adaptação de luz em interiores, a redução automática de texturas sob pressão de VRAM e a desativação do pré-passe de estêncil de espelhos em placas sem mesh shaders. Reflexos podem apresentar diferenças visuais.

### Para quem vem da 1.0.7

O atualizador da 1.0.7 procura versões estáveis. Para receber a correção de interiores agora, instale esta beta manualmente. Em **Qualidade**, confira se a iluminação de interiores está ativa e deixe a exposição em zero (padrão). Se ainda houver névoa ou janelas estouradas, informe a hora do jogo e envie uma captura da mesma câmera com e sem a opção.

### Desempenho e relatos

O objetivo é reduzir o trabalho da CPU nas cenas com muitas malhas. A rodada de desenvolvimento alternava configurações e não isolou um ganho confiável de FPS. A beta.2 usa uma configuração fixa. O limite de 30 FPS não garante 30 ou 20 FPS base. Compare a mesma cena e câmera após o carregamento, com geração de quadros desligada.

Em caso de falha, informe GPU, driver, CPU, RAM, cena e opções em [Issues](https://github.com/gabztoo/LumeGX-RDNA1/issues). Revise os registros antes de compartilhar. Para voltar, abra a instalação que guardou.

## English

Beta 2 brings the Core i3-10105, Radeon RX 5700 XT and 16 GB development profile to the public launcher. [1.0.7](https://github.com/gabztoo/LumeGX-RDNA1/releases/tag/v1.0.7) remains the stable release.

### Install or upgrade

1. Download **LumeGX-1.0.8-beta.2.zip** and extract it to a separate folder. To keep your saves, close the game, copy the previous installation and extract the ZIP over the copy. Keep the original for rollback. Beta installation is manual.
2. Open **LumeGX Launcher.exe** and check for **1.0.8-beta.2**. Under **Game**, select your own game folder and install the required dependencies. The ZIP excludes game files and HelixSR.
3. To match the RX 5700 XT reference profile, install **HelixSR** through the launcher. Then choose **Quality → 16 GB profile · 4 cores → Apply**, set **1920×1080** and press **Play**. Applying the profile preserves output resolution. Without DLSS, the profile uses FSR Balanced if FSR is installed.
4. Fresh installations start with the profile. Upgrades keep saved choices, including F10 settings. Reapply the profile after installing HelixSR or importing previous settings. Custom advanced variables can override these choices.

### What improved

- **Fewer CPU pipeline calls per mesh batch.** While preparing a batch, the CPU captures arguments and waits until replay to set compute and graphics pipelines. This avoids up to two early pipeline calls per eligible record. Immediate draws keep their previous behavior. If geometry disappears, turn off **Advanced → Defer mesh pipelines** and restart the game.
- **One lock for two objects.** Command lists can now retain a pipeline and its root signature under a single lock. Both stay alive through GPU execution. Argument buffer reuse and redundant state filtering from Beta 1 remain enabled.
- **Reference settings on first launch.** Series S, borderless, Balanced, 0.6 sharpening, 0.5 LOD, textures one level down, 2500 MB streaming budget, five recording threads and batches of 32. The launcher waits for pipeline preparation at startup, which can increase loading time. The frame cap is 30 FPS with frame generation off. RX 5000 recommendations now use DLSS Balanced at 1080p instead of Quality.
- **VRAM, mirror and interior fixes retained.** The build keeps adaptive indoor lighting, automatic texture reductions under memory pressure and the mirror stencil prepass workaround on GPUs without mesh shaders. Reflections may look different.

### Coming from 1.0.7

The 1.0.7 updater checks stable releases. To get the interior fix now, install this beta manually. Under **Quality**, check that interior lighting is enabled and set exposure to zero (default). If you still see haze or blown highlights, include the in-game time and screenshots from the same camera with the option on and off.

### Performance and feedback

The goal is to reduce CPU work in mesh-heavy scenes. The development run alternated settings and did not establish a reliable FPS gain. Beta 2 uses a fixed configuration. The 30 FPS cap does not guarantee 30 or 20 base FPS. Compare the same scene and camera after loading, with frame generation off.

Report your GPU, driver, CPU, RAM, scene and settings in [Issues](https://github.com/gabztoo/LumeGX-RDNA1/issues). Review logs before sharing. To roll back, open your previous installation.
