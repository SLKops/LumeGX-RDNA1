# LumeGX 1.0.8-beta.1 · RDNA 1

Beta de 13 de dezembro de 2026 para Radeon RX 5000. A versão estável continua sendo a [1.0.7](https://github.com/gabztoo/LumeGX-RDNA1/releases/tag/v1.0.7).

## Instalação
1. Baixe **LumeGX-1.0.8-beta.1.zip** nos arquivos da publicação. O pacote inclui o launcher e o mecanismo de execução. Use sua própria cópia do jogo.
2. Extraia em **uma pasta separada**. Para manter seus saves e opções, feche o jogo e faça uma cópia da instalação 1.0.7 antes de extrair o ZIP sobre essa cópia. Guarde a pasta original para voltar à estável.
3. Abra **LumeGX Launcher.exe**. Em **Jogo**, selecione a pasta que contém game_scarlett_master.exe e instale as dependências solicitadas. Se usar DLSS via HelixSR, instale-o pelo launcher.
4. Em **Qualidade**, escolha **Perfil de 16 GB · 4 núcleos → Aplicar** se desejar usar o perfil. O launcher não instala esta beta automaticamente.

## Mudanças
- Reuso de buffers de argumentos na CPU e redução de configurações repetidas durante o desenho de malhas. Ativos por padrão. Para comparar, desative **Avançado → Reuso de estado das malhas**.
- A iluminação de interiores se adapta à cena. Pode ser desligada em **Qualidade**. Com exposição manual, use o valor padrão para testar a adaptação.
- O perfil opcional seleciona Series S, modo Balanceado, LOD 0,5, orçamento de streaming de 2500 MB, cinco threads de gravação e lotes de 32. Ativa o reuso e a iluminação e desliga a geração de quadros. A resolução de saída é preservada.
- O log calcula FPS e desenhos no mesmo período dos percentis. O indicador em tempo real continua atualizando a cada segundo.
- O launcher reconhece a versão beta e poderá oferecer a 1.0.8 estável ou uma versão estável posterior.

## Limites e relatos
A carga varia conforme a cena e o equipamento. Os testes de desenvolvimento no i3-10105 com RX 5700 XT e 16 GB ainda tiveram trechos abaixo de 20 FPS base. Pode haver granulação e diferenças de iluminação em interiores. As limitações da 1.0.7, incluindo o pré-passo do espelho desativado, continuam valendo. Evite mudar sombras translúcidas coloridas durante a partida.

Se encontrar uma falha, informe a versão, placa, driver, CPU, memória e local da cena em [Issues](https://github.com/gabztoo/LumeGX-RDNA1/issues). Revise os registros antes de compartilhar.
