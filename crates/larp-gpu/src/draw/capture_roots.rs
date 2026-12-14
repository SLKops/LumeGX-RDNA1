//! Toggle only the redundant compute root writes before a deferred replay.
use std::sync::{
    OnceLock,
    atomic::{AtomicUsize, Ordering::Relaxed},
};

#[derive(PartialEq, Clone, Copy)]
enum Mode {
    Off,
    On,
    Alternate,
}

fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(
        || match std::env::var("LARP_MESH_CAPTURE_ROOTS").as_deref() {
            Ok("1") => Mode::On,
            Ok("alternate") => Mode::Alternate,
            _ => Mode::Off,
        },
    )
}

static INDEX: AtomicUsize = AtomicUsize::new(0);

#[inline]
pub(super) fn enabled() -> bool {
    match mode() {
        Mode::Off => false,
        Mode::On => true,
        Mode::Alternate => INDEX.load(Relaxed) & 2 != 0,
    }
}

pub(crate) fn window() {
    if mode() == Mode::Alternate {
        let n = INDEX.fetch_add(1, Relaxed);
        tracing::info!("mesh roots window {n}: capture={}", n & 2 != 0);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Arg, Sent, replay_args};
    use crate::{barriers, host, hostmem::Pool};
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::core::s;

    #[test]
    #[ignore = "requires D3D12, no title"]
    fn capture_leaves_the_gpu_untouched_until_replay() {
        let host = host::host().expect("D3D12");
        let device = &host.device;
        let code = host::compile(
            "cbuffer C : register(b0) { uint index; uint bias; };
             StructuredBuffer<uint> src : register(t0);
             RWStructuredBuffer<uint> dst : register(u0);
             [numthreads(1,1,1)] void main() { dst[index] = src[0] + bias; }",
            s!("main"),
            s!("cs_5_1"),
        )
        .unwrap();
        let root = host::root_signature_from_params(
            device,
            &[
                host::root_param_constants(0, 2),
                host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_SRV, 0),
                host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 0),
            ],
        )
        .unwrap();
        let (input, mapped) = host.upload_buffer(Pool::Bind, 256).unwrap();
        let output = host.uav_buffer(Pool::Bind, 256).unwrap();
        let read = host.read_back_buffer(Pool::Bind, 256).unwrap();
        let list = host.new_list().unwrap();
        // SAFETY: all PSO, root and buffer objects outlive synchronous execution.
        // The three writes are disjoint and the copy follows a full barrier.
        unsafe {
            let pso: ID3D12PipelineState = device
                .CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::transmute_copy(&root),
                    CS: D3D12_SHADER_BYTECODE {
                        pShaderBytecode: code.as_ptr().cast(),
                        BytecodeLength: code.len(),
                    },
                    ..Default::default()
                })
                .unwrap();
            let mut sent = Sent::default();
            let l = &list.list;
            l.SetPipelineState(&pso);
            l.SetComputeRootSignature(&root);
            let mut captures = Vec::new();
            for i in 0..3u32 {
                mapped.cast::<u32>().add(i as usize).write(i + 7);
                sent.begin(true);
                sent.capture_compute = i != 0;
                sent.constants(&list, true, 0, &[i, i * 10]);
                sent.set(
                    &list,
                    true,
                    1,
                    Arg::Srv,
                    input.GetGPUVirtualAddress() + u64::from(i) * 4,
                );
                sent.set(&list, true, 2, Arg::Uav, output.GetGPUVirtualAddress());
                if i != 0 {
                    captures.push(sent.had[1].clone());
                }
            }
            // The first dispatch should still see slot zero after both captures.
            l.Dispatch(1, 1, 1);
            for args in &captures {
                l.SetComputeRootSignature(&root);
                replay_args(l, true, args, None, None);
                l.Dispatch(1, 1, 1);
            }
            barriers::wait(&list, barriers::Wait::CopyBefore);
            l.CopyBufferRegion(&read, 0, &output, 0, 12);
            list.close();
            host.execute(&[&list]);
            let mut ptr = std::ptr::null_mut();
            read.Map(0, None, Some(&mut ptr)).unwrap();
            let result = ptr.cast::<[u32; 3]>().read();
            read.Unmap(0, None);
            list.release();
            assert_eq!(result, [7, 18, 29]);
        }
    }
}
