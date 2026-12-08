# Integração dos motores Eidos no Arkeon

Auditoria de referência: `Project-Holon/eidos` em `279f67100a5cc5f2bccd255cd6f02e6a8a8ac4ce`.
Código específico de Platinum: `pret/pokeplatinum` em `79f40c44924565dc1e88a498db9728f633dabe01`, conforme `docs/UPSTREAM_ATTRIBUTION.md`.

Este documento separa três estados: código vendorizado, código compilado/ligado e código efetivamente usado pelo runtime de Platinum. A presença de um arquivo em `third_party/eidos` não significa que ele já esteja ativo no jogo.

## Regra de arquitetura

- O Eidos fornece componentes genéricos MIT: geometria, matrizes, texturas, modelos, rasterização, sequenciador/mixer e candidatos de plataforma/backends.
- `pret/pokeplatinum` é a fonte para chamadas, estruturas, estados, serviços e comportamento próprios da quarta geração. A adaptação é feita sobre os contratos de Platinum, sem transplantar gameplay de Black/White.
- O Arkeon mantém VFS/NARC, serviços Nitro/DS, runtime, compositor, entrada e estado de jogo próprios. Os limites entre C e Rust usam ABI explícita.
- Não importar fontes de `Project-Holon/aletheia`, dados, mapas, textos, modelos, texturas, músicas ou outros assets de Black/White. Não inserir ROM, save ou dados extraídos no Git/CI.

## Matriz de integração

| Componente pedido | Fonte Eidos | Estado no Arkeon | Próxima integração |
| --- | --- | --- | --- |
| Matrizes e transformações | `engine/g3d/mtx.c` | Compilado no núcleo nativo; wrappers Rust existentes | Comparar convenções fx32/matriz com os callsites de Platinum |
| Geometria e display lists GX | `engine/g3d/gx.c`, `light.c` | Compilados; adaptador GX e testes sintéticos existentes | Ligar o estado/material Platinum e a FIFO guest ao renderer de cena |
| Texturas Nitro | `engine/g3d/texture.c` | Compilado; decoder RGBA8 exposto; há adaptação local de portabilidade | Completar cache, formatos/paletas e ciclo de vida dos recursos da sessão |
| Modelos e animação esquelética | `engine/g3d/nsbmd.c` + decoder Rust `renderer::nsbca` | `EidosNsbmdPlayer::load` resolve NSBMD/NSBTX/BCA0 via DataVfs/NARC/mods; `resolve_map_prop_animation_from_vfs` lê `arc/bm_anime_list.narc` pelos IDs MapProp e escolhe um dos quatro membros de `arc/bm_anime.narc`; `load_eidos_map_prop_nsbmd_player_from_vfs` respeita a fase de carregamento adiado; o relógio fx32 suporta `Loop`, `Easy3DOnce` e `Simple3DOnce`; `update_and_render_configured_with_eidos_nsbmd_player` envia a cena ao compositor como BG0 | Ligar os callsites do FieldSystem; reproduzir loopCount, reversed e múltiplos AnmObj no mesmo RenderObj; validar com NARCs reais/NitroSystem. BG0 continua imagem já rasterizada, sem Z da FIFO GX |
| Rasterização software | `engine/g3d/raster.c` | Compilada e exposta via GX/model renderer | Validar clipping, transparência, profundidade, luz e blending com fixtures Platinum |
| 2D (BG/OBJ) | `engine/g2d/*.c` | Núcleo selecionado já compilado; Arkeon mantém compositor/VRAM próprios | Integrar os caminhos Eidos somente onde substituam uma função comprovadamente equivalente |
| SDAT/SSEQ/SBNK/SWAR/SWAV | `engine/audio/{sdat,sseq,sbnk,swav}.c` | Fontes compiladas; `EidosAudioSession` está exposto | Adaptar acesso de recursos ao VFS Platinum e validar sequência, banco e ondas reais localmente |
| Mixer/instrumentos | `engine/audio/{mixer,player}.c` | Compilados; `EidosAudioSession` expõe máscara de trilhas/vozes, overflow de vozes, loop do player e ganho por trilha | Comparar com o mixer global Platinum, mantendo uma única arbitragem de 16 canais quando múltiplos players forem ativos |
| Janela/controles/touch | `engine/platform/platform.c` | Host SDL3 C/Rust opcional (`sdl3-host`), com teclado, gamepad D-pad/botões e stylus; `poll_input_and_publish` publica no `InputRouterHandle` existente; `PlatinumFrameCallbacks::with_sdl3_host` liga o FrameDriver ao presenter SDL3 | Integrar ciclo de vida/suspensão, controles analógicos/hot-plug completo e validar em dispositivos reais |
| Áudio de saída SDL3 | `engine/platform/platform.c` | O host opcional abre `SDL_AudioStream`; `submit_eidos_audio_session` aceita blocos do player Eidos e `render_platinum_audio` converte o mixer global Platinum float estéreo para PCM16 em 32768 Hz usando buffers fixos | Integrar o produtor ao loop contínuo de áudio, limitar fila/latência e validar em dispositivo real |
| Sincronização/pacing | `engine/platform/platform.c`, `engine/frame/frame.c` | SDL3 host possui espera fracionária baseada no relógio de alta resolução; ainda sem integração ao driver de frames Platinum | Comparar com `FramePacer`/VBlank e manter um único dono do pacing |
| OpenGL | `engine/platform/plat_gl.c` | Feature `sdl3-gl-host` agora cria contexto OpenGL 3.3, carrega funções com `SDL_GL_GetProcAddress` e apresenta o canvas final com textura reutilizada, letterboxing e filtro sharp adaptado do quad genérico Eidos | Validar o contexto em desktop real e ligar snapshots Platinum; ainda não consome `G3dSnapshot`/`G2dGpuFrame` nem acelera o pipeline GX |
| SDL3 GPU | `engine/platform/plat_sdlgpu*.c` | Fontes Eidos vendorizadas, ainda não compiladas/selecionáveis | Compilar o presenter SDL_GPU e validar upload, swapchain, sincronização e recuperação de superfície |
| Shaders | `engine/platform/shaders/` | Fontes vendorizadas; cabeçalho gerado não está presente no caminho consultado | Integrar geração de SPIR-V/DXIL conforme o build e validar nos drivers de cada alvo |

## Código já compilado no núcleo C99

O `crates/eidos-native/build.rs` seleciona atualmente unidades de:

- `engine/g2d`: affine, BG, composição, recursos e janelas;
- `engine/g3d`: GX, iluminação, matrizes, NSBMD, raster e texturas;
- `engine/audio`: mixer, player, SBNK, SDAT, SSEQ e SWAV;
- `engine/frame`: relógio e cadência base.

O crate `arkeon-eidos-native` expõe operações de matriz, textura, display list GX, modelo NSBMD e sessão SSEQ. O host oferece `load_eidos_nsbmd_scene_from_vfs`: usa `DataVfs::resolve_narc_layers`, valida o NARC com `NarcArchive`, aplica primeiro o override do membro (inclusive quando o mod fornece apenas esse membro) e passa NSBMD/NSBTX ao Eidos. O decoder NSBCA é uma implementação Rust própria em `renderer::nsbca`: lê BCA0/JNT0, NameList, canais TRS, curvas constantes/amostradas e tabelas de rotação pivot/basis; `load_eidos_nsbca_archive_from_vfs` aplica a mesma resolução de NARC/overrides. `EidosNsbmdPlayer::load` reúne esses recursos num player; `set_animation`, `advance`, `set_frame_fx32` e `update_and_apply` oferecem seleção e relógio em fx32 20.12. O modo `Once` reproduz o limite de `Easy3DAnim_Update`; `Simple3DOnce` reproduz o limite de `Simple3D_UpdateAnim`; `Loop` permite avanço/retrocesso e informa cruzamentos de extremidade. `EidosNsbmdNsbtxScene::apply_nsbca_playback` restaura a pose-base NSBMD antes de amostrar canais ausentes, evitando acumular transformações de quadros anteriores. Para MapProp, `resolve_map_prop_animation_from_vfs` lê a entrada de 20 bytes em `arc/bm_anime_list.narc`, respeita os quatro IDs de membro em `arc/bm_anime.narc` e os flags de carregamento adiado/associação adiada; `load_eidos_map_prop_nsbmd_player_from_vfs` resolve o slot por `MapPropModelID` e carrega o primeiro NSBCA do membro selecionado, conforme `NNS_G3dGetAnmByIdx(..., 0)` em Platinum. `Hardware2dHostSession::update_and_render_configured_with_eidos_nsbmd_player` atualiza, rasteriza e envia o BG0 ao compositor Platinum numa chamada. A interpolação entre amostras é linear e deve continuar sendo conferida com recursos reais/NitroSystem. O helper MapProp ainda não implementa `loopCount`, reprodução reversa, vários `AnmObj` simultâneos por `RenderObj`, nem os callsites do FieldSystem que escolhem/atualizam cada entidade. `render_g3d_frame_buffer` converte a imagem RGBA8 do Eidos para BG0; `Hardware2dHostSession::render_configured_with_eidos_nsbmd_scene` a compõe com BG/OBJ, prioridades, windows e efeitos Platinum. Esse caminho substitui a fonte BG0 do quadro e não funde o modelo ao Z-buffer da FIFO GX. A sessão SSEQ Eidos expõe track/voice masks, contagem de overflow, loop e ganhos por trilha; continua sendo um player isolado e não substitui o serviço global Platinum.

## Áudio: preservar a semântica de Platinum

O runtime de áudio atualmente ativo é `PlatinumAudioRuntime`, apoiado pelo parser/player Rust de SDAT/SSEQ e pelo `PlatinumAudioService`. Ele mantém estado compartilhado de player, alocação de 16 canais, prioridade, mute, pausas e transições de cena.

O wrapper `EidosAudioSession` prepara e mistura uma sequência SDAT, relata trilhas/vozes ativas, overflows e aceita ganho por trilha. Ele é adequado para testes e diagnóstico de SSEQ; não é substituição automática do runtime global. Cada player Eidos mantém suas próprias 16 vozes, então somar várias sessões pode ultrapassar os limites físicos do DS. A integração com Platinum deve consolidar as vozes em um único alocador global de 16 canais e traduzir os controles de player antes de qualquer troca do mixer ativo. A etapa seguinte é comparar o decoder/mixer Eidos e o serviço Rust com os mesmos recursos SDAT fornecidos pelo usuário, usando buffers locais e fixtures sintéticas na CI.

A saída física do host deve ser independente do sequenciador. O callback recebe blocos PCM já preparados, com taxa/formatos negociados na abertura do dispositivo; nele não pode haver parsing, abertura de arquivo, alocação ou espera bloqueante.

## Plataforma e backends: não transplantar o host inteiro

`engine/platform/platform.c` reúne janela, eventos, teclado, gamepads, stylus, áudio, pacing, settings e chamadas à camada de input/UI própria do Eidos. Não será ligado inteiro ao Arkeon: isso acoplaria o runtime aos fluxos de UI/settings e ao shim de input da quinta geração.

A integração SDL3 será um adaptador Arkeon, preservando contratos já existentes:

1. O helper SDL3 normaliza teclado/gamepad/toque em um snapshot com máscara de botões DS e stylus; `poll_input_and_publish` publica isso no `InputRouterHandle` de Platinum. A migração completa para `PlatformEventPump`/`PlatformInputMapper` permanece uma alternativa quando os adaptadores de evento forem ligados.
2. Botões físicos são mapeados para os bits DS definidos por Platinum. Toque/pointer é convertido para a coordenada lógica da tela inferior (256x192); os limites são validados antes da publicação.
3. Janela, gamepad, áudio e superfície respeitam suspend/resume no Android; a sessão de jogo não apresenta em uma superfície descartada.
4. A saída SDL3 consome PCM do runtime Platinum; o sequenciador não conhece SDL3.
5. OpenGL e SDL3 GPU implementam a mesma interface de apresentação. A escolha de backend é explícita e o renderer software/WGPU atual permanece fallback até a validação cruzada.

Winit/WGPU é o caminho host principal. `PlatinumFrameHostSession::render_configured_and_submit` envia o canvas composto por `HostRenderHandle`; o event loop solicita redraw e `WgpuPresenter::present` faz upload/apresentação GPU. Isso acelera a apresentação/escalonamento do canvas final, mas o framebuffer 3D que o alimenta ainda é rasterizado pelo caminho software do Arkeon/Eidos. O host SDL3 tem dois modos opcionais: `sdl3-host` usa `SDL_Renderer`, enquanto `sdl3-gl-host` cria uma superfície OpenGL 3.3 e usa um presenter estreito baseado no quad/filtro sharp genérico do Eidos. `PlatinumFrameCallbacks::with_sdl3_host` seleciona a saída SDL3 diretamente no `FrameDriver` e chama `Sdl3Host::present_platinum_frame` sobre o canvas pronto, sem conversão temporária de pixels; `with_render_handle` mantém a rota WGPU. O modo OpenGL só acelera a apresentação do canvas composto; ainda não consome o snapshot GX/2D do Eidos nem substitui o renderer de geometria. O job `sdl3-opengl` compila SDL3 3.2.0 e verifica a feature OpenGL no Linux; a execução visual em hardware real ainda precisa de validação. O host exige SDL3 de desenvolvimento via `pkg-config` ou `SDL3_ROOT`; Android permanece bloqueado até existir pacote SDL3/NDK validado. O backend SDL3 GPU do Eidos continua vendorizado, sem integração ativa.

## Ordem de execução

1. **Fechar o renderer de modelos:** conectar chamadas Easy3D/Simple3D ao loader DataVfs → NARC → NSBMD/NSBTX, depois acrescentar animações NitroSystem/NSBCA e provar uma cena de Platinum determinística.
2. **Fechar o áudio Eidos:** testar parser, SSEQ, bancos, waves, mix e comportamento multitrilha; criar adaptador do serviço global de Platinum preservando seus 16 canais e controles.
3. **Integrar o host SDL3 opcional:** ligar snapshots à entrada de Platinum, tratar ciclo de vida, filas de áudio e pacing sem trazer a UI própria do Eidos.
4. **Adicionar áudio SDL3:** callback para o PCM do runtime; confirmar 32768 Hz estéreo como taxa interna DS e tratar taxa/dispositivo host sem drift.
5. **Validar o presenter OpenGL e integrar SDL3 GPU:** compilar/selecionar o caminho SDL_GPU, gerar seus shaders e validar swapchain, resize, minimização, recuperação e superfície perdida.
6. **Ligar o código do jogo:** importar somente unidades e contratos necessários de `pret/pokeplatinum`, documentando dependências NitroSDK/NitroSystem, ABI e estado global.
7. **Provar integração:** uma cena real do jogo com as duas telas, 3D texturizado, áudio e entrada; depois ampliar para menus/mapas/batalhas.

Cada etapa precisa compilar e passar testes antes de ser marcada como concluída. Testes automatizados usam fixtures sintéticas; recursos do jogo permanecem fora do repositório.

## Proveniência

- Eidos: [Project-Holon/eidos, revisão 279f67100a5cc5f2bccd255cd6f02e6a8a8ac4ce](https://github.com/Project-Holon/eidos/tree/279f67100a5cc5f2bccd255cd6f02e6a8a8ac4ce), licença MIT reproduzida em `LICENSES/EIDOS-MIT.txt` e preservada em `third_party/eidos/LICENSE`.
- Platinum: [pret/pokeplatinum](https://github.com/pret/pokeplatinum), revisão e condição de autorização registradas em `docs/UPSTREAM_ATTRIBUTION.md`.
- Adaptadores locais e testes: `crates/eidos-native`, `crates/renderer`, `crates/engine` e `crates/platform-host`.
