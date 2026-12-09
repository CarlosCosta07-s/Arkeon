# Integração Eidos ↔ Arkeon

## Objetivo

Reutilizar o núcleo genérico do port Eidos em C99, sem transportar a lógica específica de Pokémon Black/White, e conectá-lo ao código, serviços e leitores de Pokémon Platinum já existentes no Arkeon.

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

O código nativo Eidos está isolado em `crates/eidos-native`. O adaptador `crates/renderer/src/eidos_native.rs` expõe a matriz nativa, o decoder de texturas e a execução de display lists GX com rasterização software. Testes sintéticos verificam matriz, sete tamanhos de textura, uma textura BGR555 e uma display list GX que gera framebuffer. O runtime mantém os leitores Nitro e SDAT/SSEQ Rust e o host Winit/WGPU atual. O frame host usa o compositor de hardware 2D do Eidos através de snapshots explícitos dos registradores, paletas, OAM, janelas BG/OBJ, paletas estendidas e bancos LCDC. O renderer 2D Rust permanece disponível como fallback. `EidosAudioSession` aceita os bytes SDAT já obtidos pelos leitores/FS do Arkeon e produz blocos PCM16 estéreo para o futuro callback do host; a abertura de um SDAT inválido é testada. `EidosNsbmdModel` recebe um membro NARC já lido pelo VFS do Arkeon, copia e analisa os bytes com o loader NSBMD nativo e expõe counts, metadados de shapes/nodes e renderização software com matrizes fx32. O renderer permite fornecer bindings nomeados de imagens RGBA8; o resolver do Eidos associa cada binding ao nome de textura referenciado pelas shapes, sem assumir a propriedade dos pixels.

## Componentes reutilizados

| Área | Origem | Estado |
|---|---|---|
| 2D BG/OBJ/composição | `engine/g2d/` | `hwcompose.c` e fontes portáveis compilados no alvo C11; bridge fornece estado explícito, desativa hooks de avatar Black/White e usa contrato serial; wrappers DSmem, `par.c` e `prof.c` permanecem fora do alvo |
| 3D GX/matrizes/texturas/NSBMD/rasterizador | `engine/g3d/` | alvo C99 executa decoder de texturas, GX display-list, geometria e rasterização; `hw3d.c` isolado por depender do host/captura/avatar Eidos |
| Áudio SDAT/SSEQ/SBNK/SWAR/SWAV/mixer | `engine/audio/` | vendorizado; incluído no alvo C99; sessão SSEQ PCM16 exposta ao host |
| Frame/VBlank/profiling | `engine/frame/` | vendorizado; incluído no alvo C99 |
| SDL3 host e input | `engine/platform/` | fontes preservadas; adaptador ativo pendente |
| OpenGL / SDL3 GPU | `engine/platform/plat_gl*`, `plat_sdlgpu*` | fontes preservadas; ativação pendente |
| HLSL | `engine/platform/shaders/` | fontes preservadas; geração/compilação pendente |

## Regras de integração

- Manter a linguagem C99 onde esse é o código upstream; Rust chama por interfaces C estáveis.
- Não remover os leitores Rust SDAT/SSEQ e o renderer existente até existir paridade de saída/contrato documentada.
- Não assumir que a compatibilidade Eidos com Black/White prova compatibilidade automática com Platinum.
- Revalidar estruturas, VRAM, registradores, formatos e comportamento DS com fixtures sintéticas e conteúdo Platinum permitido.
- Não compilar o `platform.c` upstream como se fosse independente: ele inclui fluxos UI/configurações/embedding do Eidos. Construir um adaptador SDL3 específico do Arkeon e usar os backends depois de retirar esses acoplamentos.
- O Winit/WGPU permanece como host ativo. O compositor 2D Eidos está ligado ao frame host Platinum; o adaptador de janela SDL3 ainda exige integração e testes nos alvos suportados.
