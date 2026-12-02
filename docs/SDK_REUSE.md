# Reutilização histórica de código do SDK

> Este documento registra uma exceção preexistente e limitada. Ele não é uma autorização para adicionar mais código do Eidos ao Arkeon.

## Decisão atual

O repositório contém uma pequena camada de primitivas genéricas de baixo nível licenciadas sob MIT e originadas do Eidos, isolada em `arkeon-ds-sdk-compat`. A origem, revisão, símbolos e aviso de licença estão listados abaixo. A integração é mantida por proveniência e compatibilidade documentadas.

A diretriz atual do projeto é implementar novas capacidades com código próprio do Arkeon. Não adicionar novos arquivos, funções, módulos, assets, ferramentas, patches, rotinas de gameplay, renderer, áudio ou interface copiados/transplantados do Eidos. A semelhança de comportamento é a meta; a implementação é nossa.

Essa lista é uma fotografia do que já existe, não uma lista de permissões futuras. Se o usuário decidir que também deseja remover integralmente essa reutilização histórica, a troca deverá ocorrer numa etapa isolada: auditar os contratos NitroSDK, escrever implementações independentes, comparar saídas e comportamento, executar testes e só então remover a origem MIT. Não remover funções antes de todos os chamadores estarem atendidos.

## Primitivas reutilizadas do Eidos

Fonte: Project-Holon/eidos, revisão 5206f0a8fbfbf7aeea1975ebb43c7e030b3fc943.

| Símbolo | Papel | Contrato relevante |
| --- | --- | --- |
| MI_CpuCopy8 | Cópia em bytes | Mantém a rotina de cópia do SDK; wrappers Rust exigem buffers distintos |
| MI_CpuCopy16 / MIi_CpuCopy16 | Cópia em unidades de 16 bits | A superfície pública exige alinhamento de 2 bytes e comprimento múltiplo de 2 |
| MI_CpuCopy32 / MIi_CpuCopy32 | Cópia em unidades de 32 bits | A superfície pública exige alinhamento de 4 bytes e comprimento múltiplo de 4 |
| MI_CpuFill8 / MI_CpuClear8 | Preenchimento/limpeza por byte | Escreve exatamente o intervalo informado |
| MI_CpuFill32 / MIi_CpuClear32 | Preenchimento por palavra | Palavras little-endian; a superfície pública exige alinhamento e múltiplo de 4 |

Foram incorporadas as unidades MIi genéricas do Eidos para cópia e preenchimento por 16/32 bits, além das primitivas MI já importadas na primeira etapa. Os helpers específicos do Eidos foram substituídos por leitura/escrita little-endian local. A licença MIT está preservada em LICENSES/EIDOS-MIT.txt e a proveniência completa está em crates/ds-sdk-compat/THIRD_PARTY_NOTICES.md.

## Matrizes de ponto fixo reutilizadas do Eidos

Fonte: Project-Holon/eidos, revisão 5206f0a8fbfbf7aeea1975ebb43c7e030b3fc943; licença MIT.

| Símbolo | Saída |
| --- | --- |
| MTX_Rot22_ | Matriz 2x2 de rotação |
| MTX_RotX33_ | Matriz 3x3 de rotação no eixo X |
| MTX_RotY33_ | Matriz 3x3 de rotação no eixo Y |
| MTX_RotZ33_ | Matriz 3x3 de rotação no eixo Z |
| MTX_RotY43_ | Matriz afim 4x3 de rotação no eixo Y |
| MTX_Scale43_ | Matriz afim 4x3 de escala |
| MTX_Identity33_ / func_0207ADC4 | Identidade 3x3 |
| MTX_Identity43_ / func_0207B598 | Identidade afim 4x3 |
| MTX_Identity44_ / func_0207BDB4 | Identidade 4x4 |
| MTX_Copy44To43_ / func_0207BDE0 | Conversão 4x4 para 4x3, descartando a quarta coluna |

Os valores são fx32 20.12 e a identidade usa 0x1000. As implementações preservam a negação em aritmética sem sinal, inclusive o caso de INT32_MIN. A inspeção dos headers públicos do NitroSDK confirmou que MTX_Rot22/RotX33/RotY33/RotZ33/RotY43/Scale43 encaminham para estes símbolos com sufixo underscore; portanto, a ligação atende aos nomes internos chamados pelas unidades C do jogo.

Também foram acrescentadas as identidades 2x2/3x3/4x3/4x4, a rotação X 4x3 e a conversão 4x4 para 4x3. Identity33/43/44 e Copy44To43 vêm do Eidos MIT; Identity22 e RotX43 foram escritas pelo Arkeon com base no layout e nas convenções das matrizes relacionadas.

Não foram importados renderer, projeção, concatenação, multiplicação de vetores, seno, cosseno ou funções trigonométricas.

## Multiplicação fx32

O Arkeon fornece FX_MulFunc, fallback selecionado pela macro FX_Mul quando as unidades do jogo forem compiladas para host. O contrato público usa intermediário assinado de 64 bits, soma 0x800 antes de deslocar 12 bits e converte o resultado para fx32. A implementação do Arkeon reproduz a regra de deslocamento aritmético para operandos negativos e preserva os 32 bits inferiores em overflow, com testes de valores negativos, fracionários e extremos.

Esta implementação foi escrita pelo Arkeon a partir do contrato documentado; não foi copiado código do NitroSDK. A árvore local de pokeplatinum-main.zip contém 304 referências a FX_Mul em 59 arquivos C/H. O uso de FX_Mul32x64c não apareceu na árvore analisada.

## Trigonometria por índice em ponto fixo

Fonte: Project-Holon/eidos, revisão 5206f0a8fbfbf7aeea1975ebb43c7e030b3fc943; licença MIT. O algoritmo de seno em 2.30 gera uma tabela intercalada de 4096 pares fx16 (sin, cos), e a interface do SDK usa angle >> 4 para indexá-la. A tabela da ROM Platinum USA Rev. 1 foi comparada integralmente: os 8192 valores fx16 correspondem exatamente à geração MIT. O Arkeon gera essas constantes durante o build, sem copiar dados do cartucho.

A API C mantém FX_SinCosTable_, FX_SinIdx e FX_CosIdx; os wrappers Rust aceitam u16 para garantir o intervalo válido. Os testes cobrem pontos de 1/8, 1/4, 1/2 e 3/4 de volta e o descarte dos quatro bits inferiores.

## Funções rápidas implementadas pelo Arkeon

A varredura da árvore pokeplatinum-main.zip fornecida para esta tarefa encontrou:

| Símbolo | Referências encontradas | Arquivos C/H |
| --- | ---: | ---: |
| MI_CpuClearFast | 93 | 43 |
| MI_CpuCopyFast | 20 | 13 |
| MI_CpuFillFast | 10 | 5 |
| MI_CpuFill16 | 26 | 12 |
| MI_CpuClear16 | 18 | 8 |

As referências acima são contagens textuais da árvore local analisada; não representam chamadas em runtime.

MI_CpuCopyFast, MI_CpuFillFast e MI_CpuClearFast não foram transplantadas de outro repositório. Suas versões C foram escritas pelo Arkeon a partir do contrato documentado: alinhamento de 4 bytes, tamanho múltiplo de 4 e processamento em blocos de 32 bytes com uma cauda em palavras. MI_CpuFill16 e MI_CpuClear16 usam as rotinas internas MIi_CpuClear16 derivadas do Eidos sob MIT.

Referências de contrato:
- https://twlsdk.randommeaninglesscharacters.com/docs/twl/TwlSDK/mi/memory/MI_CpuCopy.html
- https://twlsdk.randommeaninglesscharacters.com/docs/twl/TwlSDK/mi/memory/MI_CpuFill.html
- https://twlsdk.randommeaninglesscharacters.com/docs/twl/TwlSDK/mi/memory/MI_CpuClear.html

## API Rust segura

O crate valida comprimento e alinhamento antes de chamar C:
- cópias por 16 bits: ambos os buffers alinhados a 2 bytes e comprimento múltiplo de 2;
- cópias por 32 bits e variantes Fast: buffers alinhados a 4 bytes e comprimento múltiplo de 4;
- preenchimento/limpeza por 16 bits: destino alinhado a 2 bytes e comprimento múltiplo de 2;
- preenchimento/limpeza por 32 bits e Fast: destino alinhado a 4 bytes e comprimento múltiplo de 4;
- todas as cópias Rust rejeitam destinos menores e usam slices de origem/destino sem aliasing.

Os símbolos C MIi de baixo nível mantêm as convenções do SDK e não recebem comprimentos de buffers Rust; seu uso direto é reservado à ligação de unidades C compatíveis.

## Organização

- Implementações C e símbolos do SDK: crates/ds-sdk-compat/src/mi_memory.c e include/arkeon_mi.h.
- API hospedeira segura: crates/ds-sdk-compat/src/lib.rs.
- Build C/Rust: crates/ds-sdk-compat/build.rs.
- Aviso e texto MIT: crates/ds-sdk-compat/LICENSES/EIDOS-MIT.txt e crates/ds-sdk-compat/THIRD_PARTY_NOTICES.md.

O código de terceiros fica isolado em arkeon-ds-sdk-compat; não foi misturado ao leitor de formatos nem ao motor.

## O que não foi copiado

- Nenhuma unidade de gameplay do Eidos ou de Pokémon Black/White.
- Nenhum renderer, áudio, asset, ferramenta de extração ou código de ARM7 do Eidos.
- Nenhum código do OpenPlatinum.
- Nenhum arquivo de pret/pokeplatinum: o repositório continua sem licença geral identificada.
- Nenhuma ROM, conteúdo extraído, save ou asset do jogo.
- Nenhuma implementação do NitroSDK sem licença identificada; as variantes Fast do Arkeon são próprias.

## Testes e limites

Os testes cobrem cópia desalinhada em byte, operações alinhadas em 16/32 bits, lotes Fast de 32 bytes e caudas de palavras, endianness, tamanhos inválidos, ponteiros desalinhados, destino insuficiente e buffers vazios.

Este crate não comprova ainda a ABI integral do NitroSDK nem significa que qualquer unidade de Platinum já esteja ligada ao runtime. Cada serviço seguinte (heap, OS, FS, relógio, entrada, gráficos e áudio) precisa de uma análise independente de funções, estado global, endereços e dependências.
