# Leitor SDAT do Arkeon

## Referência e objetivo

O Eidos trata áudio como um subsistema completo: lê SDAT e os recursos SSEQ, SBNK, SWAR/SWAV e STRM, interpreta sequências, sintetiza amostras e mistura canais antes de entregar o buffer ao dispositivo. O Arkeon deve alcançar capacidade equivalente para os formatos efetivamente usados por Pokémon Platinum, mas com parsers, sequenciador, mixer, API e integração de plataforma próprios.

Referência de comportamento consultada: [Eidos — Audio: the engine and the ARM7 sound driver](https://github.com/Project-Holon/eidos/blob/main/docs/audio.md), HEAD consultado em 02/12/2026: `585494cde25dad4a663d2e46ea58448e542034a3`.

O contêiner SDAT possui cabeçalho de 0x40 bytes e até quatro blocos: SYMB, INFO, FAT e FILE. SYMB pode estar ausente; INFO, FAT e FILE são necessários para localizar recursos. A FAT usa offsets absolutos em relação ao início do arquivo SDAT e cada entrada ocupa 16 bytes. Referências estruturais: [ReverseEngineering.wiki — SDAT](https://reverseengineering.wiki/index.php/Format%3ASDAT_%28Nitro_sound_archive%29), [NitroStudio2 — Sound Data](https://gota7.github.io/NitroStudio2/specs/soundData.html) e [GBATEK — DS sound files](https://archive.ph/Ws1cO).

## Implementação existente

O módulo Rust `arkeon_nds_format::sdat` fornece `SdatArchive::parse` e mantém os bytes de entrada emprestados, sem copiar os recursos.

O leitor valida:

- assinatura SDAT, marcador little-endian, versão 1.0, tamanho total e cabeçalho fixo;
- presença opcional de SYMB e contagem coerente de três ou quatro blocos;
- assinaturas e limites de SYMB, INFO, FAT e FILE, inclusive sobreposição entre blocos;
- contagem de entradas, tamanho da tabela FAT e correspondência com a contagem declarada em FILE;
- offsets e tamanhos absolutos de cada recurso dentro da área de dados de FILE.

A API expõe blocos, entradas FAT, fatias dos recursos e uma classificação inicial das assinaturas SSEQ, SSAR, SBNK, SWAR e STRM. O parser preserva entradas FAT vazias e aceita padding externo ao tamanho interno de um bloco.

## Limites explícitos

Este incremento **não reproduz áudio** e não declara suporte funcional de áudio no jogo. Ainda faltam:

- interpretar as tabelas INFO e os nomes SYMB;
- validar cabeçalhos e dados internos de SSEQ, SSAR, SBNK, SWAR, SWAV e STRM;
- interpretar comandos e trilhas SSEQ;
- integrar o cursor SWAV ao motor de vozes, reamostrar e aplicar limites de região durante a reprodução;
- implementar instrumentos, envelopes, pan, prioridade, PSG, canais, temporização e mixer;
- integrar o buffer de áudio à saída de Windows, Linux e Android;
- verificar recursos e sequências reais de Platinum com dados selecionados localmente pelo usuário.

Os testes atuais usam apenas buffers sintéticos criados pelo próprio teste. Não dependem de ROM, SDAT extraído, firmware, amostras ou outros dados protegidos.

O parser standalone SWAV e o registro reutilizável SWAVINFO foram adicionados em [docs/SWAV_FORMAT.md](SWAV_FORMAT.md). Eles validam PCM8, PCM16 e IMA-ADPCM, decodificam esses formatos para PCM16 com limite defensivo e oferecem um cursor sem alocação para reprodução em blocos com repetição. Em ADPCM, o cursor captura e restaura o estado do preditor/índice no ponto de loop. Isso ainda não é o motor de áudio do jogo: não há reamostragem, mistura, controle de voz ou saída por dispositivo. O parser SWAR permanece pendente até que a base dos offsets e os limites de sample sejam comprovados especificamente para Platinum.

## Próxima etapa

Depois de validar o parser contra um SDAT de Platinum escolhido localmente, implementar os leitores internos de SWAR/SWAV e SBNK com testes sintéticos e limites defensivos. Em seguida, avançar para SSEQ e o mixer, mantendo o comportamento observável e a cobertura de recursos do Eidos como referência.
