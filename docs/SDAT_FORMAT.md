# Leitor SDAT do Arkeon

## Referência e objetivo

O Eidos trata áudio como um subsistema completo: lê SDAT e os recursos SSEQ, SBNK, SWAR/SWAV e STRM, interpreta sequências, sintetiza amostras e mistura canais antes de entregar o buffer ao dispositivo. O Arkeon deve alcançar capacidade equivalente para os formatos efetivamente usados por Pokémon Platinum, mas com parsers, sequenciador, mixer, API e integração de plataforma próprios.

Referência de comportamento consultada: [Eidos — Audio: the engine and the ARM7 sound driver](https://github.com/Project-Holon/eidos/blob/main/docs/audio.md), HEAD consultado em 03/12/2026: `acb9442b010298088b07dd46198e82e943a1cab2`.

O contêiner SDAT possui cabeçalho de 0x40 bytes e até quatro blocos: SYMB, INFO, FAT e FILE. SYMB pode estar ausente; INFO, FAT e FILE são necessários para localizar recursos. A FAT usa offsets absolutos em relação ao início do arquivo SDAT e cada entrada ocupa 16 bytes. Referências estruturais: [ReverseEngineering.wiki — SDAT](https://reverseengineering.wiki/index.php/Format%3ASDAT_%28Nitro_sound_archive%29), [NitroStudio2 — Sound Data](https://gota7.github.io/NitroStudio2/specs/soundData.html) e [GBATEK — DS sound files](https://archive.ph/Ws1cO).

## Implementação existente

O módulo Rust `arkeon_nds_format::sdat` fornece `SdatArchive::parse` e mantém os bytes de entrada emprestados, sem copiar os recursos. `SdatArchive::parse_info()` indexa as oito listas INFO; `parse_symbols()` indexa as listas de nomes SYMB e a lista aninhada de SSAR, quando SYMB está presente. O contrato e os campos expostos estão em [docs/SDAT_METADATA.md](SDAT_METADATA.md).

O leitor valida:

- assinatura SDAT, marcador little-endian, versão 1.0, tamanho total e cabeçalho fixo;
- presença opcional de SYMB e contagem coerente de três ou quatro blocos;
- assinaturas e limites de SYMB, INFO, FAT e FILE, inclusive sobreposição entre blocos;
- contagem de entradas, tamanho da tabela FAT e correspondência com a contagem declarada em FILE;
- offsets e tamanhos absolutos de cada recurso dentro da área de dados de FILE.

A API expõe blocos, entradas FAT, fatias dos recursos, classificação das assinaturas SSEQ/SSAR/SBNK/SWAR/STRM e metadados INFO/SYMB. O parser preserva entradas FAT vazias e aceita padding externo ao tamanho interno de um bloco. INFO e SYMB exigem cabeçalho fixo de 0x40 bytes; os offsets das oito listas são relativos ao início do bloco. O módulo `arkeon-nds-format::swar` valida o contêiner SWAR, a tabela de offsets absolutos e os registros SWAVINFO delimitados pelo próximo offset; os bytes codificados continuam emprestados do arquivo.

## Limites explícitos

Este incremento **não reproduz áudio** e não declara suporte funcional de áudio no jogo. O parser SSEQ valida o contêiner e decodifica comandos individuais conhecidos, mas não executa trilhas. Ainda faltam:

- validar os recursos SSAR e STRM, além de conferir SSEQ/SBNK/SWAR/SWAV reais de Platinum com dados selecionados localmente pelo usuário;
- implementar o interpretador por trilha SSEQ: estado, relógio/ticks, execução de OpenTrack/Jump/Call/Return/loops e sincronização das trilhas; os comandos condicionais 0xA0–0xA2 continuam explicitamente não suportados até que seus argumentos sejam confirmados;
- integrar o cursor SWAV ao motor de vozes, reamostrar, aplicar pitch e limites de região durante a reprodução;
- completar a síntese de vozes: envelopes, pan, prioridade, canais PSG (hoje apenas identificados como descritores), temporização, mistura e controle de volume;
- integrar o buffer de áudio à saída de Windows, Linux e Android;
- validar o caminho de áudio com recursos e sequências reais de Platinum fornecidos localmente.

Os testes atuais usam apenas buffers sintéticos criados pelo próprio teste. Não dependem de ROM, SDAT extraído, firmware, amostras ou outros dados protegidos.

O parser SSEQ e o decodificador de comandos estão descritos em [docs/SSEQ_FORMAT.md](SSEQ_FORMAT.md). O parser standalone SWAV e o registro reutilizável SWAVINFO estão descritos em [docs/SWAV_FORMAT.md](SWAV_FORMAT.md). Eles validam PCM8, PCM16 e IMA-ADPCM, decodificam esses formatos para PCM16 com limite defensivo e oferecem um cursor sem alocação para reprodução em blocos com repetição. Em ADPCM, o cursor captura e restaura o estado do preditor/índice no ponto de loop. O novo parser SWAR, documentado em [docs/SWAR_FORMAT.md](SWAR_FORMAT.md), resolve os offsets da tabela a partir do início do arquivo e valida os limites de cada amostra. A compatibilidade específica com arquivos reais de Platinum ainda precisa ser confirmada localmente. Isso ainda não é o motor de áudio do jogo: não há reamostragem, mistura, controle de voz ou saída por dispositivo.

## Próxima etapa

O parser SBNK valida os tipos de instrumento conhecidos, notas por tecla e regiões. `SdatArchive::resolve_sequence_note()` já liga o registro INFO SEQ ao BANK, seleciona o instrumento/tecla e resolve PCM por WAVEARC→SWAR→SWAV; os tipos PSG 2/3 retornam descritores próprios sem inventar uma amostra. O passo seguinte é transformar o decodificador SSEQ num interpretador por trilha, validar SSAR e, depois, integrar as vozes ao mixer e à saída das plataformas. A compatibilidade com recursos reais de Platinum ainda precisa ser confirmada localmente.
