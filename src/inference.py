"""Embedded in the app. No user data in arguments or temporary files."""
import json
import sys
import numpy as np

def speakers():
    import sherpa_onnx as s
    config = s.OfflineSpeakerDiarizationConfig(
        segmentation=s.OfflineSpeakerSegmentationModelConfig(
            pyannote=s.OfflineSpeakerSegmentationPyannoteModelConfig(model="segment.onnx")),
        embedding=s.SpeakerEmbeddingExtractorConfig(model="speaker.onnx"),
        clustering=s.FastClusteringConfig(num_clusters=-1, threshold=0.5),
        min_duration_on=0.3, min_duration_off=0.5)
    if not config.validate():
        raise ValueError("Invalid diarization models")
    pcm = np.frombuffer(sys.stdin.buffer.read(), dtype="<f4")
    turns = s.OfflineSpeakerDiarization(config).process(pcm).sort_by_start_time()
    return [(t.start, t.end, t.speaker) for t in turns]

def search():
    import onnxruntime as rt
    from tokenizers import Tokenizer
    rt.disable_telemetry_events()
    tok = Tokenizer.from_file("tokenizer.json")
    tok.enable_padding(pad_id=1, pad_token="<pad>")
    tok.enable_truncation(max_length=128)
    session = rt.InferenceSession("model_quantized.onnx", providers=["CPUExecutionProvider"])
    texts = json.load(sys.stdin.buffer)
    scores = []
    for i in range(0, len(texts), 32):
        batch = tok.encode_batch(texts[i:i+32])
        ids = np.array([b.ids for b in batch], dtype=np.int64)
        mask = np.array([b.attention_mask for b in batch], dtype=np.int64)
        hidden = session.run(None, {"input_ids": ids, "attention_mask": mask,
                                    "token_type_ids": np.zeros_like(ids)})[0]
        vectors = (hidden * mask[:, :, None]).sum(axis=1)
        vectors /= np.linalg.norm(vectors, axis=1, keepdims=True).clip(min=1e-9)
        if i == 0:
            query = vectors[0]
        scores.extend((vectors @ query).tolist())
    return scores[1:]

print(json.dumps(speakers() if sys.argv[1] == "speakers" else search(), allow_nan=False))
