# Integração Eidos ↔ Arkeon

## Objetivo

Reutilizar o núcleo genérico do port Eidos em C11, sem transportar a lógica específica de Pokémon Black/White, e conectá-lo ao código, serviços e leitores de Pokémon Platinum já existentes no Arkeon.

## Arquitetura ativa

```text
Pokémon Platinum (pret/pokeplatinum)
                 |
        DS services / ABI
          Rust + C FFI
                 |
    Arkeon engine / session
                 |
       frame host / hardware adapter
                 |
          Eidos native core (C11)
        g2d / g3d / audio / frame
                 |
          Winit / WGPU
                 |
          desktop / Android
```

O código nativo Eidos está isolado em `crates/eidos-native` e é compilado como C11. O adaptador `crates/renderer/src/eidos_native.rs` mantém as APIs de modelo NSBMD/NSBTX, matrizes e GX de display list. O frame host Platinum usa o `hw3d.c` do Eidos como motor 3D ativo: o consumidor da FIFO GX monta os comandos e os encaminha aos ports diretos do Eidos; o bridge vincula temporariamente snapshots de I/O, TextureData e TexturePalette provenientes da sessão guest; `SWAP_BUFFERS` publica o RGBA do Eidos no framebuffer consumido pelo compositor 2D. O Arkeon também publica GXSTAT, RAM_COUNT, POS/VEC_TEST e matrizes de resultado de volta na memória guest. O compositor 2D Eidos recebe snapshots de registradores, paletas, OAM, janelas BG/OBJ, paletas estendidas e bancos LCDC. Os renderizadores Rust anteriores continuam disponíveis como referência/fallback. A instância estática upstream `hw3d.c` é protegida por uma sessão global serial; o contrato de workers do Eidos permanece serial. `EidosAudioSession` aceita os bytes SDAT já obtidos pelos leitores/FS do Arkeon e produz blocos PCM16 estéreo para o futuro callback do host; a abertura de um SDAT inválido é testada. `EidosNsbmdModel` recebe um membro NARC já lido pelo VFS do Arkeon, copia e analisa os bytes com o loader NSBMD nativo e expõe counts, metadados de shapes/nodes e renderização software com matrizes fx32. O renderer permite fornecer bindings nomeados de imagens RGBA8; o resolver do Eidos associa cada binding ao nome de textura referenciado pelas shapes, sem assumir a propriedade dos pixels.

A ponte de entrada permanece no lado do Arkeon: Winit e SDL3 entregam snapshots normalizados e os wrappers host implementam PAD_Read/PAD_DetectFold e TP_* conforme a ABI esperada pelo código de Platinum. O Eidos fornece os motores genéricos de renderização, áudio e frame; não é usado como substituto dos serviços de entrada Nitro específicos do jogo. A ABI FSFile também é própria do Arkeon e encaminha chamadas de Platinum ao NitroFsFileRuntime/registry ROM-only.

## Componentes reutilizados

| Área | Origem | Estado |
|---|---|---|
| 2D BG/OBJ/composição | `engine/g2d/` | `hwcompose.c` e fontes portáveis compilados no alvo C11; bridge fornece estado explícito, desativa hooks de avatar Black/White e usa contrato serial; wrappers DSmem, `par.c` e `prof.c` permanecem fora do alvo |
| 3D GX/matrizes/texturas/NSBMD/rasterizador | `engine/g3d/` | `gx.c`, `texture.c`, `raster.c` e `hw3d.c` compilados no alvo C11; bridge liga ports GX, registradores de resultado e vistas guest de textura/paleta; `avatar_version` específico do port é desativado e a captura usa o compositor 2D Eidos integrado |
| Áudio SDAT/SSEQ/SBNK/SWAR/SWAV/mixer | `engine/audio/` | vendorizado; incluído no alvo C99; sessão SSEQ PCM16 exposta ao host |
| Frame/VBlank/profiling | `engine/frame/` | vendorizado; incluído no alvo C99 |
| SDL3 host e input | `engine/platform/` + adaptador Arkeon | snapshot SDL3 traduzido para botões DS/stylus e publicado nas APIs PAD/TP de Platinum; o event mapper Winit/WGPU também alimenta o mesmo contrato |
| NitroFS / FSFile | serviços próprios do Arkeon | FS_InitFile/OpenFile/ReadFile/CloseFile ligados ao NitroFsFileRuntime; não são APIs do Eidos e não importam o VFS específico de Black/White |
| MI memory primitives | `sdk/asm/MI_CpuCopy*`, `MI_CpuFill*`, `MIi_Cpu*` de Eidos selecionadas | primitivas genéricas C11 integradas ao `arkeon-ds-sdk-compat`; o Arkeon acrescenta um callback TLS que resolve endereços DS guest para os backings da sessão, sem alterar ponteiros host |
| OpenGL / SDL3 GPU | `engine/platform/plat_gl*`, `plat_sdlgpu*` | fontes preservadas; ativação pendente |
| HLSL | `engine/platform/shaders/` | fontes preservadas; geração/compilação pendente |

As primitivas MI genéricas reutilizadas do Eidos também servem ao código C original de Platinum: o Arkeon mantém as rotinas de cópia/preenchimento em `mi_memory.c`, mas adapta a fronteira de ponteiros. Enquanto uma sessão ARM9 está vinculada, endereços DS são traduzidos através do mapa da sessão antes do acesso; endereços host normais passam sem alteração. Essa adaptação é necessária para as limpezas originais de VRAM, palette e OAM e não reutiliza gameplay ou serviços ARM7 de Black/White.

## Regras de integração

- Manter a linguagem C11 usada pelo core nativo selecionado; Rust chama por interfaces C estáveis.
- Não remover os leitores Rust SDAT/SSEQ e o renderer existente até existir paridade de saída/contrato documentada.
- Não assumir que a compatibilidade Eidos com Black/White prova compatibilidade automática com Platinum.
- Revalidar estruturas, VRAM, registradores, formatos e comportamento DS com fixtures sintéticas e conteúdo Platinum permitido.
- Não compilar o `platform.c` upstream como se fosse independente: ele inclui fluxos UI/configurações/embedding do Eidos. Construir um adaptador SDL3 específico do Arkeon e usar os backends depois de retirar esses acoplamentos.
- O Winit/WGPU permanece como host ativo. Os compositores de hardware 2D e 3D do Eidos estão ligados ao frame host Platinum; o adaptador SDL3/OpenGL compila na CI, mas a migração do loop de aplicação para SDL3 ainda exige integração.
