# RV-QuantTrade 0.1

Motor **experimental** de pesquisa quantitativa e simulação para criptoativos. O núcleo é Rust, com um coletor provisório em Python (biblioteca padrão). **Nenhuma função envia ordens, acessa contas, recebe chaves de API ou movimenta dinheiro.** Os parâmetros são exemplos de pesquisa, não recomendações.

## O que já existe

- Coletor público Binance Spot: OHLCV histórico e monitoramento por polling de candles fechados.
- Validação de dados, intervalos e preços.
- Indicadores: retornos, tendência EMA, RSI de janela, volatilidade, ATR de janela e volume relativo.
- Regressão logística em Rust como baseline preditivo; ajuste de escala e pesos apenas no treino cronológico.
- Backtest spot de um candle, long-only, com custos, slippage, stake proporcional ao saldo, limite de drawdown e tamanho mínimo simulado.
- Relatório: saldo líquido, acurácia, Brier score (menor é melhor), operações, drawdown e benchmarks de caixa e negociação contínua.
- Testes automatizados e build Windows/Linux via GitHub Actions.

## Executar

Instale Rust estável ([rustup.rs](https://rustup.rs/)) e, para o coletor, Python 3.10+.

```sh
cargo test --locked
cargo run --release --locked -- demo
```

O comando demo usa dados **ficcionais** e não mede desempenho real.

### Dados públicos da Binance

```sh
python tools/fetch_binance.py --symbol BTCUSDT --interval 15m --start 2025-01-01 --end 2025-04-01 --output data/btc_15m.csv
cargo run --release --locked -- backtest data/btc_15m.csv --capital 100 --fraction 0.10 --report trades.csv
```

Para acompanhar novas velas fechadas, retire o argumento `--end` e acrescente `--watch`, usando um caminho novo. O coletor consulta apenas dados públicos; falhas de rede interrompem a coleta, evitando inventar dados. O acesso pode depender da região e da rede. O coletor não é um WebSocket e não executa simulação online automaticamente.

`--capital` é expresso na **moeda de cotação do par** (USDT para BTCUSDT, neste exemplo), não automaticamente em reais. O arquivo usa o formato `open_time,open,high,low,close,volume` (milissegundos UTC). O tamanho mínimo é uma aproximação de pesquisa, não valida filtros reais da corretora.

### Configurações do simulador

| Opção | Padrão experimental |
|---|---:|
| capital | 100 |
| fraction | 0.10 |
| fee (por lado) | 0.001 |
| slippage (por lado) | 0.0005 |
| min-order | 5 |
| confidence | 0.65 |
| max-drawdown | 0.10 |

As taxas são suposições configuráveis; verifique taxas da conta/par antes de interpretar resultados.

## Metodologia

O código usa os primeiros 70% das velas para treinamento e os 30% finais para avaliação, sem usar o resultado futuro nas features. O modelo tenta classificar se uma compra na abertura da vela seguinte e venda no fechamento dela teria retorno líquido positivo. Caso a probabilidade supere o limiar, o backtest calcula compra e venda simuladas com custos adversos. O capital usado é uma fração do patrimônio atualizado; reduz-se também em caso de perdas. O limite de drawdown suspende novas entradas após o fechamento de uma operação, não garante um preço de saída nem limita perdas intraperíodo. O benchmark sempre opera com a mesma fração e proteção.

## Limitações e próximos passos

Esta é a **versão 0.1**, não um sistema validado. O modelo não estima magnitude do ganho ou retorno esperado, as probabilidades ainda não foram calibradas, os custos são simplificados e a execução com OHLCV não representa fila de ofertas ou preenchimentos parciais. Não há stop intravela, banco de dados, interface gráfica, execução real ou WebSocket. Um único holdout não comprova robustez; resultados passados não garantem desempenho futuro.

- 0.2: validação walk-forward, calibração de probabilidades e teste multiativos; armazenamento e adaptador WebSocket.
- 0.3: paper trading persistente com livro de ofertas, filtros da corretora, falhas e reconciliação.
- Versões seguintes: dashboard e ambiente Testnet. Qualquer execução real exigirá revisão e aprovação separadas.

## Segurança

Repositório público: não adicione credenciais, dados pessoais nem arquivos locais. Não há razão para criar API keys nesta versão. Não é consultoria de investimento; criptoativos envolvem risco de perda parcial ou total.

## Referência técnica

- [Binance Spot API](https://developers.binance.com/en/docs/products/spot/rest-api)
- [Binance public historical data](https://github.com/binance/binance-public-data)
