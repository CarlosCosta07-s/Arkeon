# Avaliação de cartucho no Arkeon

## Escopo

O módulo `arkeon-cartridge::assess_platinum_image` diferencia integridade estrutural, compatibilidade com Platinum e correspondência com fingerprints conhecidos. Não distribui ROMs, não extrai dados e não garante autenticidade do dump.

## Fluxo atual

1. Preserva a posição original do leitor.
2. Mede o comprimento físico e lê somente os 0x160 bytes necessários ao cabeçalho.
3. Valida CRC16, cabeçalho e código de jogo Platinum suportado.
4. Confere o tamanho anunciado, FAT/FNT e as tabelas ARM9/ARM7 overlay.
5. Calcula SHA-1 em streaming, com buffer fixo de 8 KiB.
6. Compara código, revisão e digest com o catálogo fornecido pelo aplicativo.
7. Devolve o resultado e restaura a posição inicial do leitor.

## Estados

| Estado | Significado |
| --- | --- |
| `Verified` | Código, revisão e digest exatos constam no catálogo auditado |
| `ModifiedOrUnknown` | Estrutura válida, mas sem fingerprint correspondente; não prova adulteração |
| `Damaged` | Cabeçalho, CRC, tamanho ou estrutura inválidos |
| `Unsupported` | Código de jogo fora do perfil suportado |

## Catálogo e segurança

O catálogo está vazio intencionalmente. Nenhum hash de ROM foi incluído no Git e nenhum arquivo de jogo foi enviado à CI. Antes de adicionar um fingerprint, a equipe deve registrar sua procedência, código de jogo, revisão e a definição exata dos bytes cobertos.

SHA-1 é usado nesta etapa como identificador de arquivo legado e compatibilidade com inventários existentes; não deve ser tratado como autenticação resistente a colisões nem como prova jurídica de originalidade. Uma revisão futura deverá avaliar SHA-256 e metadados assinados para o catálogo, mantendo separado o identificador usado para compatibilidade com fontes históricas.

A avaliação atual aceita somente o comprimento e a estrutura permitidos pelo parser. Um dump Platinum estruturalmente válido, mas não catalogado, deve permanecer não verificado, e não ser rejeitado automaticamente por suspeita.

## Limites atuais

- Os códigos reconhecidos pelo perfil atual permanecem `CPUE` e `CPUF`.
- Não há catálogo oficial de fingerprints preenchido.
- Não há instalador gráfico, progresso de extração, cancelamento, cache de dados nem gestão de cópias.
- O CLI continua sendo uma ferramenta de diagnóstico, não inicia o jogo.
- A CI usa somente imagens sintéticas; não recebe ROM real nem dados extraídos.

## Testes sintéticos

O módulo cobre vetores SHA-1 vazios, curtos e de um milhão de bytes, correspondência exata código/revisão/digest, revisão incompatível, Platinum não catalogado, código não suportado, CRC incorreto, imagem truncada, cabeçalho curto e restauração da posição original do leitor.
