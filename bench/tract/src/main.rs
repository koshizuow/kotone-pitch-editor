//! RMVPE's network in tract (pure Rust) against the PyTorch output saved by tools/export_rmvpe.py: the difference,
//! the frames whose argmax agrees, and the time for the 30 s check clip.
//!     bench-tract MODEL.onnx MEL.npy SALIENCE.npy
use tract_onnx::prelude::*;

fn main() -> TractResult<()> {
    let a: Vec<String> = std::env::args().collect();
    let mel: ndarray::Array3<f32> = ndarray_npy::read_npy(&a[2])?;
    let want: ndarray::Array3<f32> = ndarray_npy::read_npy(&a[3])?;
    let frames = mel.shape()[2];
    let t = std::time::Instant::now();
    let model = tract_onnx::onnx()
        .model_for_path(&a[1])?
        .with_input_fact(0, f32::fact([1, 128, frames]).into())?
        .into_optimized()?
        .into_runnable()?;
    let load = t.elapsed().as_secs_f64();
    let t = std::time::Instant::now();
    let out = model.run(tvec!(Tensor::from(mel).into()))?;
    let run = t.elapsed().as_secs_f64();
    let got = out[0].to_array_view::<f32>()?;
    let (mut worst, mut same) = (0f32, 0usize);
    let n = want.shape()[1];
    for i in 0..n {
        let (mut ga, mut wa) = (0, 0);
        for k in 0..360 {
            worst = worst.max((got[[0, i, k]] - want[[0, i, k]]).abs());
            if got[[0, i, k]] > got[[0, i, ga]] { ga = k; }
            if want[[0, i, k]] > want[[0, i, wa]] { wa = k; }
        }
        same += (ga == wa) as usize;
    }
    println!("tract: load+optimise {load:.1} s, run {run:.2} s for {frames} frames ({:.1} s of audio); max diff {worst:.2e}, argmax same {:.4}",
             frames as f64 * 0.01, same as f64 / n as f64);
    Ok(())
}
