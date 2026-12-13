//! Exercise the actual graphics replay on a 33-pixel render target. Each
//! indirect UAV points at a different pixel index. A regular draw follows.
use crate::draw::{Arg, D3D_PRIMITIVE_TOPOLOGY, DeferredMesh, Had, replay_args};
use crate::{host, hostmem::Pool};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::s;

const SHADER: &str = r#"
RWByteAddressBuffer record : register(u0);
cbuffer Extra : register(b0) { uint bias; }
float4 vs(uint v : SV_VertexID) : SV_Position {
    return float4(v == 2 ? 3 : -1, v == 1 ? 3 : -1, 0, 1);
}
uint ps(float4 pos : SV_Position) : SV_Target {
    uint index = record.Load(0);
    if ((uint)pos.x != index) discard;
    return index + 1 + bias;
}
"#;

#[test]
#[ignore = "requires D3D12, no title"]
fn reused_bindings_preserve_indirect_pixels_and_the_next_draw() {
    let host = host::host().expect("D3D12");
    let dev = &host.device;
    let root = host::root_signature_from_params(
        dev,
        &[
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_UAV,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    Descriptor: D3D12_ROOT_DESCRIPTOR::default(),
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
            },
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    Constants: D3D12_ROOT_CONSTANTS {
                        Num32BitValues: 1,
                        ..Default::default()
                    },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_PIXEL,
            },
        ],
    )
    .unwrap();
    let vs = host::compile(SHADER, s!("vs"), s!("vs_5_1")).unwrap();
    let ps = host::compile(SHADER, s!("ps"), s!("ps_5_1")).unwrap();
    let code = |b: &[u8]| D3D12_SHADER_BYTECODE {
        pShaderBytecode: b.as_ptr().cast(),
        BytecodeLength: b.len(),
    };
    let format = DXGI_FORMAT_R32_UINT;
    let mut formats = [DXGI_FORMAT_UNKNOWN; 8];
    formats[0] = format;
    let mut blend = D3D12_BLEND_DESC::default();
    blend.RenderTarget[0].RenderTargetWriteMask = D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8;
    let samples = DXGI_SAMPLE_DESC {
        Count: 1,
        Quality: 0,
    };
    // SAFETY: live root, shaders and descriptors. Each upload is bounded by
    // its mapped buffer. All command resources live until execute has waited.
    unsafe {
        let pso: ID3D12PipelineState = dev
            .CreateGraphicsPipelineState(&D3D12_GRAPHICS_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                VS: code(&vs),
                PS: code(&ps),
                BlendState: blend,
                SampleMask: u32::MAX,
                RasterizerState: D3D12_RASTERIZER_DESC {
                    FillMode: D3D12_FILL_MODE_SOLID,
                    CullMode: D3D12_CULL_MODE_NONE,
                    DepthClipEnable: true.into(),
                    ..Default::default()
                },
                PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
                NumRenderTargets: 1,
                RTVFormats: formats,
                SampleDesc: samples,
                ..Default::default()
            })
            .unwrap();
        let (source, src) = host.upload_buffer(Pool::Bind, 33 * 256).unwrap();
        let records = host.uav_buffer(Pool::Bind, 33 * 256).unwrap();
        let gpu = records.GetGPUVirtualAddress();
        let (args, mapped) = host.upload_buffer(Pool::Bind, 2048).unwrap();
        let mut items = Vec::new();
        let mut slots = Vec::new();
        for i in 0..33usize {
            src.add(i * 256).cast::<u32>().write(i as u32);
            let at = i * 48;
            let address = gpu + i as u64 * 256;
            let words = [address as u32, (address >> 32) as u32, 3, 1, 0, 0];
            std::ptr::copy_nonoverlapping(words.as_ptr(), mapped.add(at + 20).cast::<u32>(), 6);
            items.push(DeferredMesh {
                cs: (pso.clone(), root.clone()),
                draw: Some((pso.clone(), root.clone())),
                compute_args: vec![],
                graphics_args: vec![],
                records_cs: 0,
                records_vs: Some(0),
                base: None,
                src: (args.clone(), 0),
                count: None,
                stride: 48,
                per_part: 1,
                corners: 3,
                rb: 256,
                note: None,
            });
            slots.push(Some((args.clone(), at as u64)));
        }
        let signature = crate::meshrecords::batch_signature(&root, 0, true).unwrap();
        let render = |items: &[DeferredMesh], enabled: bool| {
            let n = items.len();
            let mut target: Option<ID3D12Resource> = None;
            dev.CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES {
                    Type: D3D12_HEAP_TYPE_DEFAULT,
                    ..Default::default()
                },
                D3D12_HEAP_FLAG_NONE,
                &D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                    Width: 33,
                    Height: 1,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    Format: format,
                    SampleDesc: samples,
                    Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
                    ..Default::default()
                },
                D3D12_RESOURCE_STATE_RENDER_TARGET,
                None,
                &mut target,
            )
            .unwrap();
            let target = target.unwrap();
            let read = host.read_back_buffer(Pool::Bind, 256).unwrap();
            let list = host.new_list().unwrap();
            let l = &list.list;
            l.CopyBufferRegion(&records, 0, &source, 0, 33 * 256);
            l.ResourceBarrier(&[host::transition(
                &records,
                D3D12_RESOURCE_STATE_COPY_DEST,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            )]);
            let rtv = host.rtv(0, Some(&target), None);
            l.ClearRenderTargetView(rtv, &[0.; 4], None);
            l.OMSetRenderTargets(1, Some(&rtv), false, None);
            l.RSSetViewports(&[D3D12_VIEWPORT {
                Width: 33.,
                Height: 1.,
                MaxDepth: 1.,
                ..Default::default()
            }]);
            l.RSSetScissorRects(&[RECT {
                left: 0,
                top: 0,
                right: 33,
                bottom: 1,
            }]);
            l.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY(4));
            l.SetGraphicsRootSignature(&root);
            for (i, it) in items.iter().enumerate() {
                let prior = if enabled && i != 0 {
                    Some(&items[i - 1])
                } else {
                    None
                };
                replay_args(l, false, &it.graphics_args, Some(0), prior);
                if prior.is_none() {
                    l.SetPipelineState(&pso);
                }
                let (res, offset) = slots[i].as_ref().unwrap();
                l.ExecuteIndirect(
                    &signature,
                    1,
                    res,
                    *offset + crate::indirect::BATCH_DRAW_AT,
                    None,
                    0,
                );
            }
            if n == 0 {
                l.SetGraphicsRootSignature(&root);
                l.SetPipelineState(&pso);
                l.SetGraphicsRoot32BitConstant(1, 0, 0);
            }
            // Leave pipeline, topology and root signature as replay left them.
            l.SetGraphicsRootUnorderedAccessView(0, gpu + 32 * 256);
            l.DrawInstanced(3, 1, 0, 0);
            l.ResourceBarrier(&[host::transition(
                &target,
                D3D12_RESOURCE_STATE_RENDER_TARGET,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
            )]);
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&target),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    SubresourceIndex: 0,
                },
            };
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&read),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                        Offset: 0,
                        Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                            Format: format,
                            Width: 33,
                            Height: 1,
                            Depth: 1,
                            RowPitch: 256,
                        },
                    },
                },
            };
            l.CopyTextureRegion(&to, 0, 0, 0, &from, None);
            list.close();
            host.execute(&[&list]);
            let mut ptr = std::ptr::null_mut();
            read.Map(0, None, Some(&mut ptr)).unwrap();
            let pixels = std::slice::from_raw_parts(ptr.cast::<u32>(), 33).to_vec();
            read.Unmap(0, None);
            list.release();
            pixels
        };
        for width in [32usize, 4] {
            let bias = |i: usize| 10 + (i / width) as u32;
            for (i, item) in items.iter_mut().enumerate() {
                item.graphics_args = vec![
                    Had::default(),
                    Had {
                        kind: Arg::Constants as u8,
                        value: 0,
                        words: vec![bias(i)],
                    },
                ];
            }
            for n in [0usize, 1, 2, 32] {
                let expected: Vec<_> = (0..33)
                    .map(|i| match i {
                        32 => 33 + if n > 0 { bias(n - 1) } else { 0 },
                        i if i < n => i as u32 + 1 + bias(i),
                        _ => 0,
                    })
                    .collect();
                for enabled in [false, true] {
                    assert_eq!(
                        render(&items[..n], enabled),
                        expected,
                        "width={width} n={n} enabled={enabled}"
                    );
                }
            }
        }
    }
}
