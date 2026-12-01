# Avisos de terceiros

## Project-Holon / Eidos — MIT

O arquivo src/mi_memory.c contém implementações selecionadas derivadas de:

- sdk/asm/MI_CpuCopy8.c
- sdk/asm/MI_CpuFill8.c
- sdk/mi.c

Repositório: https://github.com/Project-Holon/eidos  
Revisão consultada: 5206f0a8fbfbf7aeea1975ebb43c7e030b3fc943  
Copyright: Copyright (c) 2026 Oukil Ilias  
Licença: MIT; texto completo em LICENSES/EIDOS-MIT.txt.

Adaptações do Arkeon: combinação das rotinas selecionadas em uma unidade C, wrappers Rust seguros, verificação de comprimentos antes da FFI e substituição de bw_wr32 por armazenamento little-endian local. Os símbolos C MI originais foram preservados para a futura integração das unidades de jogo.
