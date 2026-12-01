# Reutilização de código do SDK

## Decisão

Arkeon pode reutilizar componentes genéricos quando a licença permite e quando o contrato da função se aplica ao Nintendo DS/Platinum. A primeira integração é a família de operações de memória MI, derivada de código MIT do Eidos.

Isso altera a regra antiga de “não transplantar código do Eidos”: a proibição geral foi substituída por reutilização seletiva, arquivo a arquivo, com proveniência e avisos legais preservados. A licença de um repositório não torna todos os seus componentes automaticamente adequados ao Arkeon.

## Primeiro conjunto integrado

Fonte: Project-Holon/eidos, revisão 5206f0a8fbfbf7aeea1975ebb43c7e030b3fc943.

| Símbolo | Papel | Contrato relevante |
| --- | --- | --- |
| MI_CpuCopy8 | Cópia byte a byte | Mantém a rotina de cópia do SDK; wrappers Rust exigem buffers distintos |
| MI_CpuCopy16 | Cópia em unidades de 16 bits | Copia somente unidades completas; arredonda o tamanho para baixo |
| MI_CpuCopy32 | Cópia em unidades de 32 bits | Copia somente palavras completas; arredonda o tamanho para baixo |
| MI_CpuFill8 | Preenchimento por byte | Escreve exatamente o intervalo informado |
| MI_CpuClear8 | Limpeza por byte | Zera o intervalo informado |
| MI_CpuFill32 | Preenchimento por palavra | Escreve palavras little-endian completas; preserva a cauda menor que 4 bytes |
| MI_CpuClear32 | Limpeza por palavra | Zera palavras completas; preserva a cauda menor que 4 bytes |

A varredura da árvore pokeplatinum-main.zip fornecida para esta tarefa encontrou 448 referências a MI_CpuClear8 em 170 arquivos C/H, 212 a MI_CpuCopy8 em 76 arquivos, 111 a MI_CpuClear32 em 45 arquivos e 102 a MI_CpuCopy16 em 26 arquivos. As contagens são da revisão local analisada e incluem referências presentes nos arquivos C/H; não equivalem a chamadas executadas em runtime.

## Organização

- Implementações C e símbolos do SDK: src/mi_memory.c e include/arkeon_mi.h.
- API hospedeira segura: src/lib.rs.
- Build C/Rust: build.rs.
- Aviso e texto MIT: LICENSES/EIDOS-MIT.txt e THIRD_PARTY_NOTICES.md.

O código de terceiros fica isolado em arkeon-ds-sdk-compat; não foi misturado ao leitor de formatos nem ao motor.

## O que não foi copiado

- Nenhuma unidade de gameplay do Eidos ou de Pokémon Black/White.
- Nenhum renderer, áudio, asset, ferramenta de extração ou código de ARM7 do Eidos.
- Nenhum código do OpenPlatinum.
- Nenhum arquivo de pret/pokeplatinum: o repositório continua sem licença geral identificada na revisão consultada.
- Nenhuma ROM, conteúdo extraído, save ou asset do jogo.

## Limites e testes

O wrapper Rust valida comprimentos, rejeita destino insuficiente e nunca permite overlap entre slices de origem e destino. O caminho C mantém os símbolos MI originais para as futuras unidades de código C. Os testes cobrem alinhamento ímpar, cópias com cauda incompleta, endianness, limites, destino pequeno e buffers vazios.

Este crate não comprova ainda a ABI integral do NitroSDK nem significa que qualquer unidade de Platinum já esteja ligada ao runtime. Cada serviço seguinte (heap, OS, FS, relógio, entrada, gráficos e áudio) precisa de uma análise independente de funções, estado global, endereços e dependências.
