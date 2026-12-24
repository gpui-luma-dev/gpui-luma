//! Convert a straight-alpha BGRA8 producer to the Windows compositor's
//! premultiplied, linear P3 texture without a CPU readback.
use anyhow::{Context as _, Result};
use gpui::{CustomContent, DevicePixels, Size};
use gpui_windows::custom_draw::{Dx11CustomContext, Dx11CustomOutput, Dx11WideSdrOutput};
use std::{
    any::Any,
    sync::{Arc, Mutex},
};
use windows::{
    Win32::Graphics::{
        Direct3D::{Fxc::*, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST},
        Direct3D11::*,
    },
    core::{PCSTR, s},
};

const SHADER: &str = r#"
Texture2D<float4> source : register(t0);
SamplerState linearClamp : register(s0);

float4 vertex(uint id : SV_VertexID, out float2 uv : TEXCOORD0) : SV_Position {
    uv = float2((id << 1) & 2, id & 2);
    return float4(uv * float2(2, -2) + float2(-1, 1), 0, 1);
}

float4 fragment(float4 position : SV_Position, float2 uv : TEXCOORD0) : SV_Target {
    float4 c = source.Sample(linearClamp, uv);
    float3 rgb = (c.rgb <= 0.04045) ? c.rgb / 12.92 : pow((c.rgb + 0.055) / 1.055, 2.4);
    return float4(rgb * c.a, c.a);
}
"#;

fn compile(entry: PCSTR, profile: PCSTR) -> Result<Vec<u8>> {
    let mut code = None;
    // Source and nul-terminated entry/profile are static. Copy the bytecode
    // before dropping the blob that owns its storage.
    unsafe {
        D3DCompile(
            SHADER.as_ptr().cast(),
            SHADER.len(),
            s!("gradient-p3.hlsl"),
            None,
            None,
            entry,
            profile,
            D3DCOMPILE_ENABLE_STRICTNESS,
            0,
            &mut code,
            None,
        )?;
        let code = code.context("Missing P3 shader bytecode")?;
        Ok(std::slice::from_raw_parts(code.GetBufferPointer().cast(), code.GetBufferSize()).to_vec())
    }
}

struct Shaders {
    device: ID3D11Device,
    vertex: ID3D11VertexShader,
    pixel: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
}

impl Shaders {
    fn new(device: &ID3D11Device) -> Result<Self> {
        let vs = compile(s!("vertex"), s!("vs_5_0"))?;
        let ps = compile(s!("fragment"), s!("ps_5_0"))?;
        let (mut vertex, mut pixel, mut sampler) = (None, None, None);
        // The device copies the compiled programs and the sampler description.
        unsafe {
            device.CreateVertexShader(&vs, None, Some(&mut vertex))?;
            device.CreatePixelShader(&ps, None, Some(&mut pixel))?;
            device.CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    ComparisonFunc: D3D11_COMPARISON_NEVER,
                    MaxAnisotropy: 1,
                    ..Default::default()
                },
                Some(&mut sampler),
            )?;
        }
        Ok(Self {
            device: device.clone(),
            vertex: vertex.context("Missing P3 vertex shader")?,
            pixel: pixel.context("Missing P3 pixel shader")?,
            sampler: sampler.context("Missing P3 sampler")?,
        })
    }
}

#[derive(Default)]
pub struct Pipeline(Mutex<Option<Shaders>>);

pub struct Paint {
    source: Arc<dyn CustomContent>,
    pipeline: Arc<Pipeline>,
    cached: Mutex<Option<(Size<DevicePixels>, Dx11WideSdrOutput)>>,
}

impl Paint {
    pub fn new(source: Arc<dyn CustomContent>, pipeline: Arc<Pipeline>) -> Self {
        Self { source, pipeline, cached: Mutex::new(None) }
    }
}

impl std::fmt::Debug for Paint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DisplayP3Paint").field("source", &self.source).finish_non_exhaustive()
    }
}

impl CustomContent for Paint {
    fn prepare(&self, backend: &dyn Any, extent: Size<DevicePixels>) -> Result<Box<dyn Any>> {
        let ctx = backend.downcast_ref::<Dx11CustomContext>().context("P3 preview requires Direct3D 11")?;
        let mut cached = self.cached.lock().map_err(|_| anyhow::anyhow!("P3 cache poisoned"))?;
        if let Some((size, output)) = &*cached
            && *size == extent
            && ctx.can_reuse_wide_sdr(output)
        {
            return Ok(Box::new(output.clone()));
        }
        let mut pipeline = self.pipeline.0.lock().map_err(|_| anyhow::anyhow!("P3 pipeline poisoned"))?;
        if pipeline.as_ref().is_none_or(|p| p.device != ctx.device) {
            *pipeline = Some(Shaders::new(&ctx.device)?);
        }
        let shaders = pipeline.as_ref().context("Missing P3 pipeline")?;
        let source = self
            .source
            .prepare(backend, extent)?
            .downcast::<Dx11CustomOutput>()
            .map_err(|_| anyhow::anyhow!("Expected a BGRA8 Direct3D source"))?;
        let output = ctx.create_wide_sdr_output(extent)?;
        // Both resources belong to this host. Unbind the previous render target
        // before reading it, and record both passes in the same transaction.
        ctx.record_wide_sdr(&output, |commands, target| {
            unsafe {
                let mut view = None;
                ctx.device.CreateShaderResourceView(source.texture(), None, Some(&mut view))?;
                commands.ClearState();
                commands.OMSetRenderTargets(Some(&[Some(target.clone())]), None);
                commands.RSSetViewports(Some(&[D3D11_VIEWPORT {
                    Width: extent.width.0 as f32,
                    Height: extent.height.0 as f32,
                    MaxDepth: 1.,
                    ..Default::default()
                }]));
                commands.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
                commands.VSSetShader(&shaders.vertex, None);
                commands.PSSetShader(&shaders.pixel, None);
                commands.PSSetSamplers(0, Some(&[Some(shaders.sampler.clone())]));
                commands.PSSetShaderResources(0, Some(&[view]));
                commands.Draw(3, 0);
                commands.PSSetShaderResources(0, Some(&[None]));
            }
            Ok(())
        })?;
        *cached = Some((extent, output.clone()));
        Ok(Box::new(output))
    }
}
