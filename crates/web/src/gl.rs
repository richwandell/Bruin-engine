//! Thin helpers over `web-sys` WebGL2.

use wasm_bindgen::{JsCast, JsValue};
use web_sys::{
    HtmlCanvasElement, WebGl2RenderingContext as Gl, WebGlProgram, WebGlShader,
    WebGlUniformLocation,
};

pub fn context(canvas: &HtmlCanvasElement, antialias: bool) -> Result<Gl, String> {
    let options = js_sys::Object::new();
    for (key, value) in [("antialias", antialias), ("alpha", false)] {
        js_sys::Reflect::set(
            &options,
            &JsValue::from_str(key),
            &JsValue::from_bool(value),
        )
        .map_err(|_| "could not set context options".to_string())?;
    }
    canvas
        .get_context_with_context_options("webgl2", &options)
        .ok()
        .flatten()
        .and_then(|c| c.dyn_into::<Gl>().ok())
        .ok_or_else(|| "WebGL2 is not available on this canvas".to_string())
}

fn compile(gl: &Gl, kind: u32, source: &str) -> Result<WebGlShader, String> {
    let shader = gl.create_shader(kind).ok_or("could not create shader")?;
    gl.shader_source(&shader, source);
    gl.compile_shader(&shader);
    if gl
        .get_shader_parameter(&shader, Gl::COMPILE_STATUS)
        .is_truthy()
    {
        Ok(shader)
    } else {
        let log = gl.get_shader_info_log(&shader).unwrap_or_default();
        gl.delete_shader(Some(&shader));
        Err(format!("shader compilation failed: {log}"))
    }
}

pub fn program(gl: &Gl, vertex: &str, fragment: &str) -> Result<WebGlProgram, String> {
    let vs = compile(gl, Gl::VERTEX_SHADER, vertex)?;
    let fs = compile(gl, Gl::FRAGMENT_SHADER, fragment)?;
    let program = gl.create_program().ok_or("could not create program")?;
    gl.attach_shader(&program, &vs);
    gl.attach_shader(&program, &fs);
    gl.link_program(&program);
    // The program keeps the shaders alive for as long as it needs them.
    gl.delete_shader(Some(&vs));
    gl.delete_shader(Some(&fs));
    if gl
        .get_program_parameter(&program, Gl::LINK_STATUS)
        .is_truthy()
    {
        Ok(program)
    } else {
        let log = gl.get_program_info_log(&program).unwrap_or_default();
        Err(format!("shader linking failed: {log}"))
    }
}

pub type Uniform = Option<WebGlUniformLocation>;

/// Declares a struct of uniform locations looked up by field name.
macro_rules! uniforms {
    ($visibility:vis $name:ident { $($field:ident),* $(,)? }) => {
        $visibility struct $name {
            $($visibility $field: crate::gl::Uniform,)*
        }

        impl $name {
            fn new(
                gl: &web_sys::WebGl2RenderingContext,
                program: &web_sys::WebGlProgram,
            ) -> Self {
                Self {
                    $($field: gl.get_uniform_location(
                        program,
                        concat!("u_", stringify!($field)),
                    ),)*
                }
            }
        }
    };
}
pub(crate) use uniforms;
