# LumeGX 1.0.8-beta.3 · RDNA 1

[Português (Brasil)](#português-brasil) · [English](#english)

## Português (Brasil)

A beta.3 troca o launcher pelo **LumeGX Vista**, criado por [dgm21](https://github.com/dgm21/LumeGX-Vista), e traz o trabalho de iluminação de interiores e de CPU feito depois da beta.2. A versão estável continua sendo a [1.0.7](https://github.com/gabztoo/LumeGX-RDNA1/releases/tag/v1.0.7).

### Instalação e atualização

1. Baixe **LumeGX-1.0.8-beta.3.zip** e extraia em uma pasta separada. Para trazer seus saves, feche o jogo, copie a instalação antiga e extraia o ZIP sobre a cópia. Guarde a original. A beta é uma instalação manual: o launcher da beta.2 só procura versões estáveis. A partir do Vista, as betas podem ser escolhidas em **Ferramentas**.
2. Abra **LumeGX Launcher.exe** e confira a versão **1.0.8-beta.3**. Em **Jogo**, selecione a pasta da sua própria cópia do jogo e instale as dependências indicadas. O ZIP não inclui o jogo nem o HelixSR.
3. As opções salvas são preservadas. O perfil de referência da beta.2 continua em **Qualidade → Perfil de 16 GB · 4 núcleos**.

### O que mudou desde a beta.2

- **Novo launcher: LumeGX Vista.** Interface nova, idiomas inglês, espanhol e português, aba **Comunidade** (releases, forks e relatos), **Laboratório** opcional para o build experimental do SonicRaT em pasta separada, **Ferramentas** com histórico de versões, backups e restauração. Todo o crédito do Vista é de **dgm21**. O launcher continua com o botão **Baixar** do Preset K do HelixSR e passa a se atualizar por este repositório.
- **Iluminação de interiores ajustada** dentro do perfil de luz do dia: grade de luz local, sombras de contato, reflexo e brilho de pontos claros e um piso adaptativo para as sombras. Se notar névoa, janelas estouradas ou interiores escuros demais, envie capturas da mesma câmera.
- **Arquivos danificados identificados.** Uma leitura do DirectStorage que falha agora diz o nome do arquivo, e um arquivo que não descompacta é apontado como provavelmente danificado (issue #14).
- **Reorganização do envio de lotes de malhas.** Os argumentos ficam num conjunto por thread e as raízes de cálculo são capturadas no lote. Novas opções experimentais ficam **desligadas** por padrão.

### Desempenho e relatos

Esta beta não promete ganho de FPS. Compare a mesma cena e câmera após o carregamento, com geração de quadros desligada.

Em caso de falha, informe GPU, driver, CPU, RAM, cena e opções em [Issues](https://github.com/gabztoo/LumeGX-RDNA1/issues). Revise os registros antes de compartilhar. Para voltar, abra a instalação que guardou ou restaure a versão anterior em **Ferramentas** no launcher.

## English

Beta 3 replaces the launcher with **LumeGX Vista** by [dgm21](https://github.com/dgm21/LumeGX-Vista) and brings the interior lighting and CPU work done after Beta 2. [1.0.7](https://github.com/gabztoo/LumeGX-RDNA1/releases/tag/v1.0.7) remains the stable release.

### Install or upgrade

1. Download **LumeGX-1.0.8-beta.3.zip** and extract it to a separate folder. To keep your saves, close the game, copy the previous installation and extract the ZIP over the copy. Keep the original for rollback. Beta installation is manual: the Beta 2 launcher only checks stable releases. From Vista on, betas can be chosen under **Tools**.
2. Open **LumeGX Launcher.exe** and check for **1.0.8-beta.3**. Under **Game**, select your own game folder and install the required dependencies. The ZIP excludes game files and HelixSR.
3. Saved settings are kept. The Beta 2 reference profile is still under **Quality → 16 GB profile · 4 cores**.

### What changed since Beta 2

- **New launcher: LumeGX Vista.** A new interface in English, Spanish and Portuguese, a **Community** tab (releases, forks and reports), an optional **Lab** for SonicRaT's experimental build in a separate folder, and **Tools** with release history, backups and restore. All credit for Vista goes to **dgm21**. The launcher keeps the HelixSR Preset K **Get it** button and now updates itself from this repository.
- **Interior lighting retuned** within the daylight profile: a local light grid, contact shadows, highlight reflection and glow, and an adaptive shadow floor. If you see haze, blown-out windows or interiors that are too dark, send screenshots from the same camera.
- **Damaged files named.** A failed DirectStorage read now names its file, and a file that does not inflate is reported as most likely damaged (issue #14).
- **Mesh batch replay reorganized.** Arguments come from a per-thread pool and compute roots are captured with the batch. New experimental switches stay **off** by default.

### Performance and feedback

This beta claims no FPS gain. Compare the same scene and camera after loading, with frame generation off.

Report your GPU, driver, CPU, RAM, scene and settings in [Issues](https://github.com/gabztoo/LumeGX-RDNA1/issues). Review logs before sharing. To roll back, open your previous installation or restore the previous version under **Tools** in the launcher.
