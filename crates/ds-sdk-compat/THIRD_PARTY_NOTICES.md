# Avisos de terceiros

## Project-Holon / Eidos — MIT

O arquivo src/mi_memory.c contém implementações selecionadas derivadas de:

- sdk/asm/MI_CpuCopy8.c
- sdk/asm/MI_CpuFill8.c
- sdk/asm/MIi_CpuClear16.c
- sdk/asm/MIi_CpuCopy16.c
- sdk/asm/MIi_CpuClear32.c
- sdk/asm/MIi_CpuCopy32.c
- sdk/mi.c

Repositório: https://github.com/Project-Holon/eidos  
Revisão consultada: 5206f0a8fbfbf7aeea1975ebb43c7e030b3fc943  
Copyright: Copyright (c) 2026 Oukil Ilias  
Licença: MIT; texto completo em LICENSES/EIDOS-MIT.txt.

A tabela FX_SinCosTable_ e a geração de seno em ponto fixo são derivadas do algoritmo em engine/g2d/affine.c (mesma revisão e licença). Arkeon gera os 8192 valores fx16 como constantes C durante o build, sem incorporar bytes de ROM. A camada expõe FX_SinIdx/FX_CosIdx e wrappers Rust fx_sin_idx/fx_cos_idx.

Adaptações do Arkeon: combinação das rotinas MI selecionadas em uma unidade C, substituição dos helpers de leitura/escrita little-endian do port de origem, wrappers Rust seguros com validação de tamanho/alinhamento e aliases para símbolos internos MIi usados pelo SDK. Os símbolos C MI/MIi foram preservados para a futura integração das unidades de jogo.

O arquivo src/mtx.c contém as funções genéricas de construção de matrizes derivadas de:
- sdk/asm/MTX_Rot22_.c
- sdk/asm/MTX_RotX33_.c
- sdk/asm/MTX_RotY33_.c
- sdk/asm/MTX_RotZ33_.c
- sdk/asm/MTX_RotY43_.c
- sdk/asm/MTX_Scale43_.c
- sdk/asm/func_0207ADC4.c
- sdk/asm/func_0207B598.c
- sdk/asm/func_0207BDB4.c
- sdk/asm/func_0207BDE0.c

Os tipos MtxFx22/MtxFx33/MtxFx43/MtxFx44 foram declarados localmente com o mesmo armazenamento contíguo de fx32 do SDK, sem copiar os headers de terceiros. MTX_Identity22_ e MTX_RotX43_ foram implementadas independentemente pelo Arkeon a partir do layout e das convenções das matrizes relacionadas.

As rotinas MI_CpuCopyFast, MI_CpuFillFast e MI_CpuClearFast foram implementadas independentemente pelo Arkeon com base no contrato público de alinhamento e tamanho da documentação do SDK; não são cópias do NitroSDK.

O arquivo src/fx_arith.c implementa independentemente o fallback host FX_MulFunc a partir da fórmula pública do SDK (intermediário de 64 bits, soma 0x800 e deslocamento de 12 bits). Não foi copiado código-fonte do NitroSDK.
