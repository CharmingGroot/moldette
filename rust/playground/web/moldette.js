const encoder = new TextEncoder();
const decoder = new TextDecoder();

/**
 * Instantiates the bytes of the module and returns its `evaluate` function,
 * which takes `{config, input, records, reference_time}` and returns
 * `{diagnostics, added_columns, records, output, error}`.
 */
export async function load(bytes) {
  const { instance } = await WebAssembly.instantiate(bytes);
  const { memory, request_buffer, evaluate, result_buffer } = instance.exports;
  return (request) => {
    const text = encoder.encode(JSON.stringify(request));
    const start = request_buffer(text.length);
    new Uint8Array(memory.buffer, start, text.length).set(text);
    const length = evaluate();
    return JSON.parse(decoder.decode(new Uint8Array(memory.buffer, result_buffer(), length)));
  };
}
