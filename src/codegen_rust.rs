use crate::ast::*;
use crate::types::{logical_result_ty, ClassSig, FnSig, Ty, TypeEnv};
use std::collections::{HashMap, HashSet};
use std::process::Command;

#[derive(Clone, Debug)]
enum ScalarConst {
    Int(i64),
    Float(f64),
    Bool(bool),
}

pub struct RustCodegen<'a> {
    prog: &'a Program,
    env: &'a TypeEnv,
    scalar_consts: HashMap<String, ScalarConst>,
    runtime_consts: HashSet<String>,
    fn_defs: HashMap<String, &'a FunctionDef>,
    class_defs: HashMap<String, &'a ClassDef>,
}

impl<'a> RustCodegen<'a> {
    pub fn generate(prog: &'a Program, env: &'a TypeEnv) -> Result<String, String> {
        let mut fn_defs = HashMap::new();
        for f in &prog.functions {
            fn_defs.insert(f.name.clone(), f);
        }
        let mut class_defs = HashMap::new();
        for cls in &prog.classes {
            class_defs.insert(cls.name.clone(), cls);
        }

        let mut cg = RustCodegen {
            prog,
            env,
            scalar_consts: HashMap::new(),
            runtime_consts: HashSet::new(),
            fn_defs,
            class_defs,
        };

        // Evaluate compile-time scalar constants
        for stmt in &prog.stmts {
            if let Stmt::Assign {
                target: AssignTarget::Var(name),
                value,
            } = stmt
            {
                if is_constant_name(name) {
                    if let Some(sc) = eval_scalar_const(value, &cg.scalar_consts) {
                        cg.scalar_consts.insert(name.clone(), sc);
                    } else {
                        cg.runtime_consts.insert(name.clone());
                    }
                }
            }
        }

        let mut out = String::with_capacity(8192);
        out.push_str(RUST_RUNTIME_PRELUDE);
        out.push('\n');

        // 1. Emit scalar constants
        let mut sorted_scalars: Vec<_> = cg.scalar_consts.iter().collect();
        sorted_scalars.sort_by_key(|(k, _)| *k);
        for (name, sc) in sorted_scalars {
            match sc {
                ScalarConst::Int(i) => {
                    out.push_str(&format!("const C_{}: i64 = {};\n", sanitize(name), i));
                }
                ScalarConst::Float(f) => {
                    out.push_str(&format!(
                        "const C_{}: f64 = {};\n",
                        sanitize(name),
                        fmt_f64_lit(*f)
                    ));
                }
                ScalarConst::Bool(b) => {
                    out.push_str(&format!("const C_{}: bool = {};\n", sanitize(name), b));
                }
            }
        }

        // 2. Emit thread_local slots for non-scalar top-level constants
        if !cg.runtime_consts.is_empty() {
            out.push_str("thread_local! {\n");
            let mut sorted_rt: Vec<_> = cg.runtime_consts.iter().collect();
            sorted_rt.sort();
            for name in sorted_rt {
                let cty = env.constants.get(name).cloned().unwrap_or(Ty::Dynamic);
                out.push_str(&format!(
                    "    static C_{}: RefCell<Option<{}>> = const {{ RefCell::new(None) }};\n",
                    sanitize(name),
                    rust_ty(&cty)
                ));
            }
            out.push_str("}\n\n");
        }

        // 3. Emit structs and methods for Ruby classes
        for cls in &prog.classes {
            let csig = env.classes.get(&cls.name).unwrap();
            cg.emit_class(&mut out, cls, csig)?;
        }

        // 4. Emit top-level functions
        for f in &prog.functions {
            let fsig = env.functions.get(&f.name).unwrap();
            cg.emit_function(&mut out, f, fsig)?;
        }

        // 5. Emit `main()`
        cg.emit_main(&mut out)?;

        Ok(out)
    }

    fn emit_class(&self, out: &mut String, cls: &ClassDef, csig: &ClassSig) -> Result<(), String> {
        let sname = format!("RrClass_{}", sanitize(&cls.name));
        out.push_str(&format!("struct {} {{\n", sname));
        for fld in &cls.fields {
            let fty = csig.fields.get(fld).cloned().unwrap_or(Ty::Dynamic);
            if is_copy_ty(&fty) {
                out.push_str(&format!(
                    "    f_{}: Cell<{}>,\n",
                    sanitize(fld),
                    rust_ty(&fty)
                ));
            } else {
                out.push_str(&format!(
                    "    f_{}: RefCell<Option<{}>>,\n",
                    sanitize(fld),
                    rust_ty(&fty)
                ));
            }
        }
        out.push_str("}\n\n");

        out.push_str(&format!(
            "impl RubyDisplayElem for Rc<{}> {{\n    fn rb_inspect(&self) -> String {{ \"#<{}>\".to_string() }}\n}}\n",
            sname, cls.name
        ));
        out.push_str(&format!(
            "impl RubyKey for Rc<{}> {{\n    fn rk_eq(&self, other: &Self) -> bool {{ Rc::ptr_eq(self, other) }}\n    fn rk_hash<H: std::hash::Hasher>(&self, state: &mut H) {{ (Rc::as_ptr(self) as usize).hash(state); }}\n}}\n",
            sname
        ));
        out.push_str(&format!(
            "impl RubyObj for {} {{\n    fn rb_str(&self) -> String {{ \"#<{}>\".to_string() }}\n    fn rb_inspect(&self) -> String {{ \"#<{}>\".to_string() }}\n    fn rb_id(&self) -> usize {{ std::ptr::from_ref(self) as usize }}\n}}\n\n",
            sname, cls.name, cls.name
        ));

        out.push_str(&format!("impl {} {{\n", sname));

        out.push_str("    #[inline]\n    fn __empty() -> Rc<Self> {\n");
        out.push_str("        Rc::new(Self {\n");
        for fld in &cls.fields {
            let fty = csig.fields.get(fld).cloned().unwrap_or(Ty::Dynamic);
            if is_copy_ty(&fty) {
                out.push_str(&format!(
                    "            f_{}: Cell::new({}),\n",
                    sanitize(fld),
                    default_expr(&fty)
                ));
            } else {
                out.push_str(&format!(
                    "            f_{}: RefCell::new(None),\n",
                    sanitize(fld)
                ));
            }
        }
        out.push_str("        })\n    }\n\n");

        // Constructor `rb_new`
        let init_method = cls.methods.iter().find(|m| m.name == "initialize");
        let init_sig = csig.methods.get("initialize");
        out.push_str("    #[inline]\n    fn rb_new(");
        if let (Some(im), Some(isig)) = (init_method, init_sig) {
            for (i, (pname, _)) in im.params.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(&format!(
                    "p_{}: {}",
                    sanitize(pname),
                    rust_ty(&isig.params[i])
                ));
            }
        }
        out.push_str(") -> Rc<Self> {\n");
        out.push_str("        let this = Self::__empty();\n");
        if let Some(im) = init_method {
            out.push_str("        this.m_initialize(");
            for (i, (pname, _)) in im.params.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(&format!("p_{}", sanitize(pname)));
            }
            out.push_str(");\n");
        }
        out.push_str("        this\n    }\n\n");

        // Methods
        for m in &cls.methods {
            let msig = csig.methods.get(&m.name).unwrap();
            let mname = method_ident(&m.name);
            out.push_str(&format!("    #[inline]\n    fn {}(self: &Rc<Self>", mname));
            for (i, (pname, _)) in m.params.iter().enumerate() {
                out.push_str(&format!(
                    ", mut v_{}: {}",
                    sanitize(pname),
                    rust_ty(&msig.params[i])
                ));
            }
            out.push_str(&format!(") -> {} {{\n", rust_ty(&msig.ret)));

            let param_set: HashSet<&str> = m.params.iter().map(|(p, _)| p.as_str()).collect();
            let mut local_keys: Vec<_> = msig.locals.keys().collect();
            local_keys.sort();
            for lname in local_keys {
                if !param_set.contains(lname.as_str()) {
                    let lty = msig.locals.get(lname).unwrap();
                    out.push_str(&format!(
                        "        let mut v_{}: {} = {};\n",
                        sanitize(lname),
                        rust_ty(lty),
                        default_expr(lty)
                    ));
                }
            }

            let ctx = EmitCtx {
                current_class: Some(&cls.name),
                is_top_level: false,
                locals: &msig.locals,
                ret_ty: &msig.ret,
            };
            self.emit_stmts(out, &m.body, &ctx, 2)?;
            if msig.ret != Ty::Void && !ends_with_return(&m.body) {
                out.push_str(&format!("        {}\n", default_expr(&msig.ret)));
            }
            out.push_str("    }\n\n");
        }

        out.push_str("}\n\n");
        Ok(())
    }

    fn emit_function(&self, out: &mut String, f: &FunctionDef, fsig: &FnSig) -> Result<(), String> {
        out.push_str(&format!("fn rb_fn_{}(", sanitize(&f.name)));
        for (i, (pname, _)) in f.params.iter().enumerate() {
            if i > 0 {
                out.push_str(", ");
            }
            out.push_str(&format!(
                "mut v_{}: {}",
                sanitize(pname),
                rust_ty(&fsig.params[i])
            ));
        }
        out.push_str(&format!(") -> {} {{\n", rust_ty(&fsig.ret)));

        let param_set: HashSet<&str> = f.params.iter().map(|(p, _)| p.as_str()).collect();
        let mut local_keys: Vec<_> = fsig.locals.keys().collect();
        local_keys.sort();
        for lname in local_keys {
            if !param_set.contains(lname.as_str()) {
                let lty = fsig.locals.get(lname).unwrap();
                out.push_str(&format!(
                    "    let mut v_{}: {} = {};\n",
                    sanitize(lname),
                    rust_ty(lty),
                    default_expr(lty)
                ));
            }
        }

        let ctx = EmitCtx {
            current_class: None,
            is_top_level: false,
            locals: &fsig.locals,
            ret_ty: &fsig.ret,
        };
        self.emit_stmts(out, &f.body, &ctx, 1)?;
        if fsig.ret != Ty::Void && !ends_with_return(&f.body) {
            out.push_str(&format!("    {}\n", default_expr(&fsig.ret)));
        }
        out.push_str("}\n\n");
        Ok(())
    }

    fn emit_main(&self, out: &mut String) -> Result<(), String> {
        out.push_str("fn main() {\n");
        out.push_str("    rb_script_main();\n");
        out.push_str("    rb_flush_stdout();\n");
        out.push_str("}\n\n");

        out.push_str("fn rb_script_main() {\n");
        let mut local_keys: Vec<_> = self.env.top_locals.keys().collect();
        local_keys.sort();
        for lname in local_keys {
            let lty = self.env.top_locals.get(lname).unwrap();
            out.push_str(&format!(
                "    let mut v_{}: {} = {};\n",
                sanitize(lname),
                rust_ty(lty),
                default_expr(lty)
            ));
        }

        let ctx = EmitCtx {
            current_class: None,
            is_top_level: true,
            locals: &self.env.top_locals,
            ret_ty: &Ty::Void,
        };
        self.emit_stmts(out, &self.prog.stmts, &ctx, 1)?;
        out.push_str("}\n");
        Ok(())
    }

    fn emit_stmts(
        &self,
        out: &mut String,
        stmts: &[Stmt],
        ctx: &EmitCtx,
        indent: usize,
    ) -> Result<(), String> {
        let pad = "    ".repeat(indent);
        for stmt in stmts {
            match stmt {
                Stmt::Assign { target, value } => match target {
                    AssignTarget::Var(name) => {
                        if ctx.is_top_level && is_constant_name(name) {
                            if self.scalar_consts.contains_key(name) {
                                continue;
                            }
                            let cty = self.env.constants.get(name).cloned().unwrap_or(Ty::Dynamic);
                            let rhs = self.emit_expr_coerced(value, &cty, ctx)?;
                            out.push_str(&format!(
                                "{}C_{}.with(|c| *c.borrow_mut() = Some({}));\n",
                                pad,
                                sanitize(name),
                                rhs
                            ));
                        } else {
                            let lty = ctx.locals.get(name).cloned().unwrap_or(Ty::Dynamic);
                            let rhs = self.emit_expr_coerced(value, &lty, ctx)?;
                            out.push_str(&format!("{}v_{} = {};\n", pad, sanitize(name), rhs));
                        }
                    }
                    AssignTarget::IVar(ivar) => {
                        let cname = ctx
                            .current_class
                            .ok_or_else(|| format!("@{} outside class", ivar))?;
                        let csig = self.env.classes.get(cname).unwrap();
                        let fty = csig.fields.get(ivar).cloned().unwrap_or(Ty::Dynamic);
                        let rhs = self.emit_expr_coerced(value, &fty, ctx)?;
                        if is_copy_ty(&fty) {
                            out.push_str(&format!(
                                "{}self.f_{}.set({});\n",
                                pad,
                                sanitize(ivar),
                                rhs
                            ));
                        } else {
                            out.push_str(&format!(
                                "{}*self.f_{}.borrow_mut() = Some({});\n",
                                pad,
                                sanitize(ivar),
                                rhs
                            ));
                        }
                    }
                    AssignTarget::Index { object, index } => {
                        let oty = self.env.expr_ty(object, ctx.locals, ctx.current_class);
                        let obj_code = self.emit_expr(object, ctx)?;
                        if let Ty::Hash(kty, vty) = oty {
                            let val_code = self.emit_expr_coerced(value, &vty, ctx)?;
                            if *kty == Ty::Str {
                                let key_ref = if let Expr::Var(vname) = index.as_ref() {
                                    if !is_constant_name(vname)
                                        && ctx.locals.get(vname) == Some(&Ty::Str)
                                    {
                                        format!("&v_{}", sanitize(vname))
                                    } else {
                                        let kc = self.emit_expr_coerced(index, &kty, ctx)?;
                                        format!("&({})", kc)
                                    }
                                } else {
                                    let kc = self.emit_expr_coerced(index, &kty, ctx)?;
                                    format!("&({})", kc)
                                };
                                out.push_str(&format!(
                                    "{}{{ let __h = {}; let __v = {}; __h.set_str({}, __v); }}\n",
                                    pad, obj_code, val_code, key_ref
                                ));
                            } else {
                                let kc = self.emit_expr_coerced(index, &kty, ctx)?;
                                out.push_str(&format!(
                                    "{}{{ let __h = {}; let __k = {}; let __v = {}; __h.set(__k, __v); }}\n",
                                    pad, obj_code, kc, val_code
                                ));
                            }
                        } else {
                            let idx_code = self.emit_expr_coerced(index, &Ty::Int, ctx)?;
                            let array_code = if matches!(oty, Ty::Array(_))
                                && is_simple_expr(index)
                                && is_simple_expr(value)
                            {
                                match object.as_ref() {
                                    Expr::Var(name)
                                        if !is_constant_name(name)
                                            && matches!(
                                                ctx.locals.get(name),
                                                Some(Ty::Array(_))
                                            ) =>
                                    {
                                        format!("&v_{}", sanitize(name))
                                    }
                                    _ => obj_code.clone(),
                                }
                            } else {
                                obj_code.clone()
                            };
                            let elem_ty = match oty {
                                Ty::Array(inner) => *inner,
                                _ => Ty::Dynamic,
                            };
                            let val_code = self.emit_expr_coerced(value, &elem_ty, ctx)?;
                            let setter_call = match &elem_ty {
                                Ty::Nullable(_) => "__arr.set_opt(__i, __v)",
                                Ty::Dynamic => "__arr.set_dyn(__i, __v)",
                                _ => "__arr.set(__i, __v)",
                            };
                            out.push_str(&format!(
                                "{}{{ let __arr = {}; let __i = {}; let __v = {}; {}; }}\n",
                                pad, array_code, idx_code, val_code, setter_call
                            ));
                        }
                    }
                    AssignTarget::Field { object, field } => {
                        let oty = self.env.expr_ty(object, ctx.locals, ctx.current_class);
                        let setter = format!("{}=", field);
                        if let Ty::Class(cname) = oty {
                            let csig = self.env.classes.get(&cname).unwrap();
                            let param_ty = csig
                                .methods
                                .get(&setter)
                                .and_then(|m| m.params.first().cloned())
                                .or_else(|| csig.fields.get(field).cloned())
                                .unwrap_or(Ty::Dynamic);
                            let obj_code = self.emit_expr(object, ctx)?;
                            let val_code = self.emit_expr_coerced(value, &param_ty, ctx)?;
                            out.push_str(&format!(
                                "{}{}.{}({});\n",
                                pad,
                                obj_code,
                                method_ident(&setter),
                                val_code
                            ));
                        } else {
                            return Err(format!("Cannot set field '{}' on non-class type", field));
                        }
                    }
                },

                Stmt::If {
                    cond,
                    then_body,
                    elsif_branches,
                    else_body,
                } => {
                    let c_str = self.emit_cond(cond, ctx)?;
                    out.push_str(&format!("{}if {} {{\n", pad, c_str));
                    self.emit_stmts(out, then_body, ctx, indent + 1)?;
                    out.push_str(&format!("{}}}", pad));
                    for (ec, eb) in elsif_branches {
                        let ec_str = self.emit_cond(ec, ctx)?;
                        out.push_str(&format!(" else if {} {{\n", ec_str));
                        self.emit_stmts(out, eb, ctx, indent + 1)?;
                        out.push_str(&format!("{}}}", pad));
                    }
                    if !else_body.is_empty() {
                        out.push_str(" else {\n");
                        self.emit_stmts(out, else_body, ctx, indent + 1)?;
                        out.push_str(&format!("{}}}", pad));
                    }
                    out.push('\n');
                }

                Stmt::Case { .. } => unreachable!("Stmt::Case is desugared in parser"),

                Stmt::While { cond, body } => {
                    let c_str = self.emit_cond(cond, ctx)?;
                    out.push_str(&format!("{}while {} {{\n", pad, c_str));
                    self.emit_stmts(out, body, ctx, indent + 1)?;
                    out.push_str(&format!("{}}}\n", pad));
                }

                Stmt::ForRange {
                    var,
                    start,
                    end,
                    inclusive,
                    body,
                } => {
                    let s_code = self.emit_expr_coerced(start, &Ty::Int, ctx)?;
                    let e_code = self.emit_expr_coerced(end, &Ty::Int, ctx)?;
                    let vty = ctx.locals.get(var).cloned().unwrap_or(Ty::Int);
                    let range_op = if *inclusive { "..=" } else { ".." };
                    out.push_str(&format!(
                        "{}for __r in ({}){range_op}({}) {{\n",
                        pad, s_code, e_code
                    ));
                    let coerced_r = coerce_code("__r", &Ty::Int, &vty);
                    out.push_str(&format!(
                        "{}    v_{} = {};\n",
                        pad,
                        sanitize(var),
                        coerced_r
                    ));
                    self.emit_stmts(out, body, ctx, indent + 1)?;
                    out.push_str(&format!("{}}}\n", pad));
                }

                Stmt::ForEach {
                    var,
                    collection,
                    body,
                } => {
                    let cty = self.env.expr_ty(collection, ctx.locals, ctx.current_class);
                    let elem_ty = match cty {
                        Ty::Array(inner) => *inner,
                        _ => Ty::Dynamic,
                    };
                    let getter = match &elem_ty {
                        Ty::Nullable(_) => "get_opt",
                        Ty::Dynamic => "get_dyn",
                        _ => "get",
                    };
                    let vty = ctx.locals.get(var).cloned().unwrap_or(elem_ty.clone());
                    let item_expr =
                        coerce_code(&format!("__coll.{}(__idx)", getter), &elem_ty, &vty);
                    let coll_code = self.emit_expr(collection, ctx)?;
                    out.push_str(&format!(
                        "{}{{ let __coll = {}; let __n = __coll.len(); for __idx in 0..__n {{\n",
                        pad, coll_code
                    ));
                    out.push_str(&format!(
                        "{}    v_{} = {};\n",
                        pad,
                        sanitize(var),
                        item_expr
                    ));
                    self.emit_stmts(out, body, ctx, indent + 1)?;
                    out.push_str(&format!("{}}} }}\n", pad));
                }

                Stmt::Return(opt_e) => {
                    if let Some(e) = opt_e {
                        if *ctx.ret_ty == Ty::Void {
                            let ecode = self.emit_expr(e, ctx)?;
                            out.push_str(&format!("{}let _ = {}; return;\n", pad, ecode));
                        } else {
                            let ecode = self.emit_expr_coerced(e, ctx.ret_ty, ctx)?;
                            out.push_str(&format!("{}return {};\n", pad, ecode));
                        }
                    } else if *ctx.ret_ty == Ty::Void {
                        out.push_str(&format!("{}return;\n", pad));
                    } else {
                        out.push_str(&format!("{}return {};\n", pad, default_expr(ctx.ret_ty)));
                    }
                }

                Stmt::Break => {
                    out.push_str(&format!("{}break;\n", pad));
                }

                Stmt::Next => {
                    out.push_str(&format!("{}continue;\n", pad));
                }

                Stmt::Expr(expr) => {
                    if let Expr::Call { name, args } = expr {
                        if matches!(name.as_str(), "puts" | "print" | "p") {
                            self.emit_print_stmt(out, name, args, ctx, &pad)?;
                            continue;
                        }
                    }
                    let ecode = self.emit_expr(expr, ctx)?;
                    out.push_str(&format!("{}let _ = {};\n", pad, ecode));
                }
            }
        }
        Ok(())
    }

    fn emit_print_stmt(
        &self,
        out: &mut String,
        name: &str,
        args: &[Expr],
        ctx: &EmitCtx,
        pad: &str,
    ) -> Result<(), String> {
        let newline = name != "print";
        let inspect = name == "p";

        if args.is_empty() {
            if name == "puts" {
                out.push_str(&format!("{}rb_write_text(\"\", true);\n", pad));
            }
            return Ok(());
        }

        // Evaluate all arguments BEFORE taking a mutable borrow of `RR_STDOUT`,
        // preserving exact print ordering if an argument itself prints!
        let mut rendered = Vec::with_capacity(args.len());
        for a in args {
            let aty = self.env.expr_ty(a, ctx.locals, ctx.current_class);
            let acode = self.emit_expr(a, ctx)?;
            rendered.push(format_value_code(&acode, &aty, inspect));
        }

        out.push_str(&format!(
            "{}{{ let __rr_lines = [{}]; for __rr_line in &__rr_lines {{ rb_write_text(__rr_line, {}); }} }}\n",
            pad,
            rendered.join(", "),
            newline
        ));
        Ok(())
    }

    fn emit_p_expr(&self, args: &[Expr], ctx: &EmitCtx) -> Result<String, String> {
        match args.len() {
            0 => Ok("()".to_string()),
            1 => {
                let aty = self.env.expr_ty(&args[0], ctx.locals, ctx.current_class);
                let acode = self.emit_expr(&args[0], ctx)?;
                let disp = format_value_code("__rr_p0_ref", &aty, true);
                let clone_or_copy = if is_copy_ty(&aty) {
                    "__rr_p0"
                } else {
                    "__rr_p0.clone()"
                };
                Ok(format!(
                    "{{ let __rr_p0 = {}; let __rr_p0_ref = {}; let __rr_s = {}; rb_write_text(&__rr_s, true); __rr_p0 }}",
                    acode, clone_or_copy, disp
                ))
            }
            _ => {
                let mut elem_ty = Ty::Unknown;
                for a in args {
                    elem_ty = elem_ty.unify(&self.env.expr_ty(a, ctx.locals, ctx.current_class));
                }
                let elem_ty = elem_ty.finalize();
                let mut binds = Vec::new();
                let mut prints = Vec::new();
                let mut vec_items = Vec::new();
                for (i, a) in args.iter().enumerate() {
                    let aty = self.env.expr_ty(a, ctx.locals, ctx.current_class);
                    let ac = self.emit_expr(a, ctx)?;
                    let vname = format!("__rr_p{}", i);
                    binds.push(format!("let {} = {};", vname, ac));
                    let ref_expr = if is_copy_ty(&aty) {
                        vname.clone()
                    } else {
                        format!("{}.clone()", vname)
                    };
                    let disp = format_value_code(&ref_expr, &aty, true);
                    prints.push(format!(
                        "let __s{} = {}; rb_write_text(&__s{}, true);",
                        i, disp, i
                    ));
                    vec_items.push(coerce_code(&vname, &aty, &elem_ty));
                }
                Ok(format!(
                    "{{ {} {} RrVec::<{}>::from_vec(vec![{}]) }}",
                    binds.join(" "),
                    prints.join(" "),
                    rust_ty(&elem_ty),
                    vec_items.join(", ")
                ))
            }
        }
    }

    fn emit_cond(&self, expr: &Expr, ctx: &EmitCtx) -> Result<String, String> {
        let ety = self.env.expr_ty(expr, ctx.locals, ctx.current_class);
        let code = self.emit_expr(expr, ctx)?;
        Ok(match ety {
            Ty::Bool => code,
            Ty::Void => format!("{{ let _ = {}; false }}", code),
            Ty::Nullable(inner) => {
                if *inner == Ty::Bool {
                    format!("matches!({}, Some(true))", code)
                } else {
                    format!("({}).is_some()", code)
                }
            }
            Ty::Dynamic => format!("({}).is_truthy()", code),
            _ => format!("{{ let _ = {}; true }}", code),
        })
    }

    fn emit_expr_coerced(&self, expr: &Expr, target: &Ty, ctx: &EmitCtx) -> Result<String, String> {
        if let Ty::Array(inner) = target {
            match expr {
                Expr::ArrayLit(elems) => {
                    let mut items = Vec::with_capacity(elems.len());
                    for e in elems {
                        items.push(self.emit_expr_coerced(e, inner, ctx)?);
                    }
                    return Ok(format!(
                        "RrVec::<{}>::from_vec(vec![{}])",
                        rust_ty(inner),
                        items.join(", ")
                    ));
                }
                Expr::ArrayFill { len, value } => {
                    let lcode = self.emit_expr_coerced(len, &Ty::Int, ctx)?;
                    let vcode = self.emit_expr_coerced(value, inner, ctx)?;
                    return Ok(format!(
                        "RrVec::<{}>::fill({}, {})",
                        rust_ty(inner),
                        lcode,
                        vcode
                    ));
                }
                _ => {}
            }
        }
        if let Ty::Hash(kty, vty) = target {
            if let Expr::HashLit(entries) = expr {
                return self.emit_hash_lit_typed(entries, kty, vty, ctx);
            }
        }

        let actual = self.env.expr_ty(expr, ctx.locals, ctx.current_class);
        let code = self.emit_expr(expr, ctx)?;
        if &actual == target {
            return Ok(code);
        }
        Ok(coerce_code(&code, &actual, target))
    }

    fn emit_hash_lit_typed(
        &self,
        entries: &[(Expr, Expr)],
        kty: &Ty,
        vty: &Ty,
        ctx: &EmitCtx,
    ) -> Result<String, String> {
        if entries.is_empty() {
            return Ok(format!(
                "RrHash::<{}, {}>::with_capacity(0)",
                rust_ty(kty),
                rust_ty(vty)
            ));
        }
        let mut inserts = Vec::with_capacity(entries.len());
        for (k, v) in entries {
            let kc = self.emit_expr_coerced(k, kty, ctx)?;
            let vc = self.emit_expr_coerced(v, vty, ctx)?;
            inserts.push(format!("__h.set({}, {});", kc, vc));
        }
        Ok(format!(
            "{{ let mut __h = RrHash::<{}, {}>::with_capacity({}); {} __h }}",
            rust_ty(kty),
            rust_ty(vty),
            entries.len(),
            inserts.join(" ")
        ))
    }

    fn emit_expr(&self, expr: &Expr, ctx: &EmitCtx) -> Result<String, String> {
        match expr {
            Expr::Int(v) => Ok(format!("{}i64", v)),
            Expr::Float(v) => Ok(fmt_f64_lit(*v)),
            Expr::Bool(b) => Ok(format!("{}", b)),
            Expr::Nil => Ok("()".to_string()),
            Expr::Str(s) => Ok(format!("{:?}.to_string()", s)),
            Expr::Interp(nodes) => {
                let mut parts = Vec::new();
                for n in nodes {
                    match n {
                        InterpNode::Lit(s) => {
                            parts.push(format!("__s.push_str({:?});", s));
                        }
                        InterpNode::Expr(e) => {
                            let ety = self.env.expr_ty(e, ctx.locals, ctx.current_class);
                            let ec = self.emit_expr(e, ctx)?;
                            let disp = format_value_code(&ec, &ety, false);
                            parts.push(format!("__s.push_str(&({}));", disp));
                        }
                    }
                }
                Ok(format!(
                    "{{ let mut __s = String::new(); {} __s }}",
                    parts.join(" ")
                ))
            }
            Expr::Var(name) => {
                if is_constant_name(name) {
                    if self.scalar_consts.contains_key(name) {
                        Ok(format!("C_{}", sanitize(name)))
                    } else {
                        Ok(format!(
                            "C_{}.with(|c| c.borrow().clone().unwrap())",
                            sanitize(name)
                        ))
                    }
                } else {
                    let lty = ctx.locals.get(name).cloned().unwrap_or(Ty::Dynamic);
                    if is_copy_ty(&lty) {
                        Ok(format!("v_{}", sanitize(name)))
                    } else {
                        Ok(format!("v_{}.clone()", sanitize(name)))
                    }
                }
            }
            Expr::IVar(ivar) => {
                let cname = ctx
                    .current_class
                    .ok_or_else(|| format!("@{} outside class", ivar))?;
                let csig = self.env.classes.get(cname).unwrap();
                let fty = csig.fields.get(ivar).cloned().unwrap_or(Ty::Dynamic);
                if is_copy_ty(&fty) {
                    Ok(format!("self.f_{}.get()", sanitize(ivar)))
                } else {
                    Ok(format!(
                        "self.f_{}.borrow().clone().unwrap()",
                        sanitize(ivar)
                    ))
                }
            }
            Expr::SelfRef => Ok("Rc::clone(self)".to_string()),
            Expr::ArrayLit(elems) => {
                let arr_ty = self.env.expr_ty(expr, ctx.locals, ctx.current_class);
                let elem_ty = match arr_ty {
                    Ty::Array(inner) => *inner,
                    _ => Ty::Dynamic,
                };
                if elems.is_empty() {
                    Ok(format!(
                        "RrVec::<{}>::from_vec(Vec::new())",
                        rust_ty(&elem_ty)
                    ))
                } else {
                    let mut items = Vec::new();
                    for e in elems {
                        items.push(self.emit_expr_coerced(e, &elem_ty, ctx)?);
                    }
                    Ok(format!(
                        "RrVec::<{}>::from_vec(vec![{}])",
                        rust_ty(&elem_ty),
                        items.join(", ")
                    ))
                }
            }
            Expr::ArrayFill { len, value } => {
                let arr_ty = self.env.expr_ty(expr, ctx.locals, ctx.current_class);
                let elem_ty = match arr_ty {
                    Ty::Array(inner) => *inner,
                    _ => Ty::Dynamic,
                };
                let lcode = self.emit_expr_coerced(len, &Ty::Int, ctx)?;
                let vcode = self.emit_expr_coerced(value, &elem_ty, ctx)?;
                Ok(format!(
                    "RrVec::<{}>::fill({}, {})",
                    rust_ty(&elem_ty),
                    lcode,
                    vcode
                ))
            }
            Expr::RangeToArray {
                start,
                end,
                inclusive,
            } => {
                let s = self.emit_expr_coerced(start, &Ty::Int, ctx)?;
                let e = self.emit_expr_coerced(end, &Ty::Int, ctx)?;
                let op = if *inclusive { "..=" } else { ".." };
                Ok(format!(
                    "RrVec::<i64>::from_vec((({}){op}({})).collect())",
                    s, e
                ))
            }
            Expr::HashLit(entries) => {
                let hty = self.env.expr_ty(expr, ctx.locals, ctx.current_class);
                let (kty, vty) = match hty {
                    Ty::Hash(k, v) => (*k, *v),
                    _ => (Ty::Dynamic, Ty::Dynamic),
                };
                self.emit_hash_lit_typed(entries, &kty, &vty, ctx)
            }
            Expr::Unary { op, expr: inner } => {
                let ity = self.env.expr_ty(inner, ctx.locals, ctx.current_class);
                match op {
                    UnOp::Neg => {
                        let ic = self.emit_expr(inner, ctx)?;
                        match ity {
                            Ty::Int | Ty::Float => Ok(format!("(-({}))", ic)),
                            _ => Ok(format!("rr_neg({})", coerce_code(&ic, &ity, &Ty::Dynamic))),
                        }
                    }
                    UnOp::Not => {
                        let c = self.emit_cond(inner, ctx)?;
                        Ok(format!("(!({}))", c))
                    }
                }
            }
            Expr::Binary { op, left, right } => self.emit_binary(*op, left, right, ctx),
            Expr::Ternary {
                cond,
                then_expr,
                else_expr,
            } => {
                let res_ty = self.env.expr_ty(expr, ctx.locals, ctx.current_class);
                let c = self.emit_cond(cond, ctx)?;
                let t = self.emit_expr_coerced(then_expr, &res_ty, ctx)?;
                let e = self.emit_expr_coerced(else_expr, &res_ty, ctx)?;
                Ok(format!("(if {} {{ {} }} else {{ {} }})", c, t, e))
            }
            Expr::Index { object, index } => {
                let oty = self.env.expr_ty(object, ctx.locals, ctx.current_class);
                let mut ocode = self.emit_expr(object, ctx)?;
                match oty {
                    Ty::Array(ref inner) => {
                        if is_simple_expr(index) {
                            if let Expr::Var(name) = object.as_ref() {
                                if !is_constant_name(name)
                                    && matches!(ctx.locals.get(name), Some(Ty::Array(_)))
                                {
                                    ocode = format!("v_{}", sanitize(name));
                                }
                            }
                        }
                        let icode = self.emit_expr_coerced(index, &Ty::Int, ctx)?;
                        match inner.as_ref() {
                            Ty::Nullable(_) => Ok(format!("{}.get_opt({})", ocode, icode)),
                            Ty::Dynamic => Ok(format!("{}.get_dyn({})", ocode, icode)),
                            _ => Ok(format!("{}.get({})", ocode, icode)),
                        }
                    }
                    Ty::Hash(ref kty, ref vty) => {
                        let raw_opt = if **kty == Ty::Str {
                            let key_ref = if let Expr::Var(vname) = index.as_ref() {
                                if !is_constant_name(vname)
                                    && ctx.locals.get(vname) == Some(&Ty::Str)
                                {
                                    format!("&v_{}", sanitize(vname))
                                } else {
                                    let kc = self.emit_expr_coerced(index, kty, ctx)?;
                                    format!("&({})", kc)
                                }
                            } else {
                                let kc = self.emit_expr_coerced(index, kty, ctx)?;
                                format!("&({})", kc)
                            };
                            format!("{}.get_str({})", ocode, key_ref)
                        } else {
                            let kc = self.emit_expr_coerced(index, kty, ctx)?;
                            format!("{}.get(&({}))", ocode, kc)
                        };
                        match vty.as_ref() {
                            Ty::Dynamic => Ok(format!("{}.unwrap_or(RrVal::Nil)", raw_opt)),
                            Ty::Nullable(_) => Ok(format!("{}.flatten()", raw_opt)),
                            _ => Ok(raw_opt),
                        }
                    }
                    Ty::Str => {
                        let icode = self.emit_expr_coerced(index, &Ty::Int, ctx)?;
                        if is_pure_integer_index(index) {
                            if let Expr::Var(name) = object.as_ref() {
                                if self.runtime_consts.contains(name) {
                                    return Ok(format!(
                                        "C_{}.with(|c| rb_str_index(c.borrow().as_ref().unwrap(), {}))",
                                        sanitize(name), icode
                                    ));
                                }
                                if ctx.locals.get(name) == Some(&Ty::Str) {
                                    return Ok(format!(
                                        "rb_str_index(&v_{}, {})",
                                        sanitize(name),
                                        icode
                                    ));
                                }
                            }
                        }
                        Ok(format!("rb_str_index(&{}, {})", ocode, icode))
                    }
                    _ => {
                        let icode = self.emit_expr_coerced(index, &Ty::Int, ctx)?;
                        Ok(format!("rr_index(&{}, {})", ocode, icode))
                    }
                }
            }
            Expr::Call { name, args } => match name.as_str() {
                "puts" | "print" => {
                    let mut buf = String::new();
                    self.emit_print_stmt(&mut buf, name, args, ctx, "")?;
                    Ok(format!("{{ {} }}", buf.trim()))
                }
                "p" => self.emit_p_expr(args, ctx),
                "sprintf" | "format" => {
                    let fmt_code = self.emit_expr_coerced(&args[0], &Ty::Str, ctx)?;
                    let mut dyn_args = Vec::new();
                    for a in &args[1..] {
                        let aty = self.env.expr_ty(a, ctx.locals, ctx.current_class);
                        let ac = self.emit_expr(a, ctx)?;
                        dyn_args.push(coerce_code(&ac, &aty, &Ty::Dynamic));
                    }
                    Ok(format!(
                        "rb_sprintf(&({}), &[{}])",
                        fmt_code,
                        dyn_args.join(", ")
                    ))
                }
                _ => {
                    if let Some(fsig) = self.env.functions.get(name) {
                        let fdef = self.fn_defs.get(name).unwrap();
                        let mut call_args = Vec::new();
                        for i in 0..fdef.params.len() {
                            if i < args.len() {
                                call_args.push(self.emit_expr_coerced(
                                    &args[i],
                                    &fsig.params[i],
                                    ctx,
                                )?);
                            } else if let Some(def_e) = &fdef.params[i].1 {
                                call_args.push(self.emit_expr_coerced(
                                    def_e,
                                    &fsig.params[i],
                                    ctx,
                                )?);
                            }
                        }
                        Ok(format!(
                            "rb_fn_{}({})",
                            sanitize(name),
                            call_args.join(", ")
                        ))
                    } else if let Some(cname) = ctx.current_class {
                        let csig = self.env.classes.get(cname).unwrap();
                        let msig = csig.methods.get(name).ok_or_else(|| {
                            format!("Undefined method '{}' in class '{}'", name, cname)
                        })?;
                        let mdef = self
                            .class_defs
                            .get(cname)
                            .and_then(|cd| cd.methods.iter().find(|m| m.name == *name))
                            .unwrap();
                        let mut call_args = Vec::new();
                        for i in 0..mdef.params.len() {
                            if i < args.len() {
                                call_args.push(self.emit_expr_coerced(
                                    &args[i],
                                    &msig.params[i],
                                    ctx,
                                )?);
                            } else if let Some(def_e) = &mdef.params[i].1 {
                                call_args.push(self.emit_expr_coerced(
                                    def_e,
                                    &msig.params[i],
                                    ctx,
                                )?);
                            }
                        }
                        Ok(format!(
                            "self.{}({})",
                            method_ident(name),
                            call_args.join(", ")
                        ))
                    } else {
                        Err(format!("Unknown function '{}'", name))
                    }
                }
            },
            Expr::MethodCall {
                receiver,
                method,
                args,
            } => self.emit_method_call(receiver, method, args, ctx),
            Expr::BlockCall {
                receiver,
                method,
                param,
                body,
                value,
            } => self.emit_block_call(expr, receiver, method, param, body, value, ctx),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_block_call(
        &self,
        full_expr: &Expr,
        receiver: &Expr,
        method: &str,
        param: &str,
        body: &[Stmt],
        value: &Expr,
        ctx: &EmitCtx,
    ) -> Result<String, String> {
        let rty = self.env.expr_ty(receiver, ctx.locals, ctx.current_class);
        let elem_ty = match rty {
            Ty::Array(inner) => *inner,
            _ => Ty::Dynamic,
        };
        let param_ty = ctx.locals.get(param).cloned().unwrap_or(elem_ty.clone());
        let res_ty = self.env.expr_ty(full_expr, ctx.locals, ctx.current_class);

        let mut body_code = String::new();
        self.emit_stmts(&mut body_code, body, ctx, 2)?;

        let param_ref = if is_copy_ty(&param_ty) {
            format!("v_{}", sanitize(param))
        } else {
            format!("v_{}.clone()", sanitize(param))
        };

        let (acc_init, step_code, acc_finish) = match method {
            "map" => {
                let out_elem_ty = match res_ty {
                    Ty::Array(inner) => *inner,
                    _ => Ty::Dynamic,
                };
                let val_c = self.emit_expr_coerced(value, &out_elem_ty, ctx)?;
                (
                    format!(
                        "let mut __acc: Vec<{}> = Vec::new();",
                        rust_ty(&out_elem_ty)
                    ),
                    format!("__acc.push({});", val_c),
                    format!("RrVec::<{}>::from_vec(__acc)", rust_ty(&out_elem_ty)),
                )
            }
            "select" => {
                let out_elem_ty = match res_ty {
                    Ty::Array(inner) => *inner,
                    _ => elem_ty.clone(),
                };
                let cond_c = self.emit_cond(value, ctx)?;
                let item_c = coerce_code(&param_ref, &param_ty, &out_elem_ty);
                (
                    format!(
                        "let mut __acc: Vec<{}> = Vec::new();",
                        rust_ty(&out_elem_ty)
                    ),
                    format!("if {} {{ __acc.push({}); }}", cond_c, item_c),
                    format!("RrVec::<{}>::from_vec(__acc)", rust_ty(&out_elem_ty)),
                )
            }
            "reject" => {
                let out_elem_ty = match res_ty {
                    Ty::Array(inner) => *inner,
                    _ => elem_ty.clone(),
                };
                let cond_c = self.emit_cond(value, ctx)?;
                let item_c = coerce_code(&param_ref, &param_ty, &out_elem_ty);
                (
                    format!(
                        "let mut __acc: Vec<{}> = Vec::new();",
                        rust_ty(&out_elem_ty)
                    ),
                    format!("if !({}) {{ __acc.push({}); }}", cond_c, item_c),
                    format!("RrVec::<{}>::from_vec(__acc)", rust_ty(&out_elem_ty)),
                )
            }
            "count" => {
                let cond_c = self.emit_cond(value, ctx)?;
                (
                    "let mut __acc: i64 = 0;".to_string(),
                    format!("if {} {{ __acc += 1; }}", cond_c),
                    "__acc".to_string(),
                )
            }
            "any?" => {
                let cond_c = self.emit_cond(value, ctx)?;
                (
                    "let mut __acc: bool = false;".to_string(),
                    format!("if {} {{ __acc = true; break; }}", cond_c),
                    "__acc".to_string(),
                )
            }
            "all?" => {
                let cond_c = self.emit_cond(value, ctx)?;
                (
                    "let mut __acc: bool = true;".to_string(),
                    format!("if !({}) {{ __acc = false; break; }}", cond_c),
                    "__acc".to_string(),
                )
            }
            other => return Err(format!("Unsupported block method '{}'", other)),
        };

        if let Expr::RangeToArray {
            start,
            end,
            inclusive,
        } = receiver
        {
            let s_code = self.emit_expr_coerced(start, &Ty::Int, ctx)?;
            let e_code = self.emit_expr_coerced(end, &Ty::Int, ctx)?;
            let range_op = if *inclusive { "..=" } else { ".." };
            let bind_param = coerce_code("__r", &Ty::Int, &param_ty);
            Ok(format!(
                "{{ {} for __r in ({}){range_op}({}) {{ v_{} = {}; {} {} }} {} }}",
                acc_init,
                s_code,
                e_code,
                sanitize(param),
                bind_param,
                body_code.trim(),
                step_code,
                acc_finish
            ))
        } else {
            let getter = match &elem_ty {
                Ty::Nullable(_) => "get_opt",
                Ty::Dynamic => "get_dyn",
                _ => "get",
            };
            let item_expr = coerce_code(&format!("__coll.{}(__idx)", getter), &elem_ty, &param_ty);
            let coll_code = self.emit_expr(receiver, ctx)?;
            Ok(format!(
                "{{ let __coll = {}; let __n = __coll.len(); {} for __idx in 0..__n {{ v_{} = {}; {} {} }} {} }}",
                coll_code,
                acc_init,
                sanitize(param),
                item_expr,
                body_code.trim(),
                step_code,
                acc_finish
            ))
        }
    }

    fn emit_binary(
        &self,
        op: BinOp,
        left: &Expr,
        right: &Expr,
        ctx: &EmitCtx,
    ) -> Result<String, String> {
        let lty = self.env.expr_ty(left, ctx.locals, ctx.current_class);
        let rty = self.env.expr_ty(right, ctx.locals, ctx.current_class);

        // Short-circuit `&&` and `||`: evaluate LHS exactly ONCE and preserve Ruby operand value!
        if matches!(op, BinOp::And | BinOp::Or) {
            let lc = self.emit_expr(left, ctx)?;
            if matches!(
                lty,
                Ty::Int | Ty::Float | Ty::Str | Ty::Array(_) | Ty::Hash(_, _) | Ty::Class(_)
            ) {
                return if op == BinOp::Or {
                    Ok(lc)
                } else {
                    let rc = self.emit_expr(right, ctx)?;
                    Ok(format!("{{ let _ = {}; {} }}", lc, rc))
                };
            }
            if lty == Ty::Void {
                return if op == BinOp::And {
                    Ok(format!("{{ let _ = {}; () }}", lc))
                } else {
                    let rc = self.emit_expr(right, ctx)?;
                    Ok(format!("{{ let _ = {}; {} }}", lc, rc))
                };
            }
            if lty == Ty::Bool && rty == Ty::Bool {
                let rc = self.emit_expr(right, ctx)?;
                let sym = if op == BinOp::And { "&&" } else { "||" };
                return Ok(format!("({} {} {})", lc, sym, rc));
            }

            let res_ty = logical_result_ty(op, &lty, &rty).finalize();
            if op == BinOp::Or {
                if let Ty::Nullable(inner) = &lty {
                    let rhs_coerced = self.emit_expr_coerced(right, &res_ty, ctx)?;
                    if **inner == Ty::Bool {
                        let some_true = coerce_code("true", &Ty::Bool, &res_ty);
                        return Ok(format!(
                            "match {} {{ Some(true) => {}, _ => {} }}",
                            lc, some_true, rhs_coerced
                        ));
                    } else {
                        let some_val = coerce_code("__rr_v", inner, &res_ty);
                        return Ok(format!(
                            "match {} {{ Some(__rr_v) => {}, None => {} }}",
                            lc, some_val, rhs_coerced
                        ));
                    }
                }
            }

            let cond_check = match &lty {
                Ty::Bool => "__rr_lhs".to_string(),
                Ty::Nullable(inner) if **inner == Ty::Bool => {
                    "matches!(__rr_lhs, Some(true))".to_string()
                }
                Ty::Nullable(_) => "__rr_lhs.is_some()".to_string(),
                Ty::Dynamic => "__rr_lhs.is_truthy()".to_string(),
                _ => "true".to_string(),
            };
            let lhs_coerced = coerce_code("__rr_lhs", &lty, &res_ty);
            let rhs_coerced = self.emit_expr_coerced(right, &res_ty, ctx)?;
            let (when_truthy, when_falsy) = if op == BinOp::And {
                (rhs_coerced, lhs_coerced)
            } else {
                (lhs_coerced, rhs_coerced)
            };
            return Ok(format!(
                "{{ let __rr_lhs = {}; if {} {{ {} }} else {{ {} }} }}",
                lc, cond_check, when_truthy, when_falsy
            ));
        }

        // String `%` formatting (`"%.9f" % energy`)
        if op == BinOp::Mod && lty == Ty::Str {
            let fmt_code = self.emit_expr(left, ctx)?;
            if let Expr::ArrayLit(items) = right {
                let mut dargs = Vec::new();
                for it in items {
                    let ity = self.env.expr_ty(it, ctx.locals, ctx.current_class);
                    let ic = self.emit_expr(it, ctx)?;
                    dargs.push(coerce_code(&ic, &ity, &Ty::Dynamic));
                }
                return Ok(format!(
                    "rb_sprintf(&({}), &[{}])",
                    fmt_code,
                    dargs.join(", ")
                ));
            } else {
                let rc = self.emit_expr(right, ctx)?;
                let darg = coerce_code(&rc, &rty, &Ty::Dynamic);
                return Ok(format!("rb_sprintf(&({}), &[{}])", fmt_code, darg));
            }
        }

        // Array `<<` push
        if op == BinOp::Shl {
            if let Ty::Array(elem_ty) = &lty {
                let lc = self.emit_expr(left, ctx)?;
                let rc = self.emit_expr_coerced(right, elem_ty, ctx)?;
                return Ok(format!("{}.push({})", lc, rc));
            }
        }

        // Array `+` concatenation
        if op == BinOp::Add {
            if let (Ty::Array(ea), Ty::Array(eb)) = (&lty, &rty) {
                let elem_ty = ea.unify(eb).finalize();
                let target_arr = Ty::Array(Box::new(elem_ty));
                let lc = self.emit_expr_coerced(left, &target_arr, ctx)?;
                let rc = self.emit_expr_coerced(right, &target_arr, ctx)?;
                return Ok(format!("{}.concat(&({}))", lc, rc));
            }
        }

        // String `+` and `*`
        if op == BinOp::Add && lty == Ty::Str && rty == Ty::Str {
            let lc = self.emit_expr(left, ctx)?;
            let rc = self.emit_expr(right, ctx)?;
            return Ok(format!("format!(\"{{}}{{}}\", {}, {})", lc, rc));
        }
        if op == BinOp::Mul && lty == Ty::Str && rty == Ty::Int {
            let lc = self.emit_expr(left, ctx)?;
            let rc = self.emit_expr(right, ctx)?;
            return Ok(format!("{}.repeat(({}).max(0) as usize)", lc, rc));
        }

        // Comparing one indexed character with a one-character literal does not
        // need to allocate either temporary String.
        if matches!(op, BinOp::Eq | BinOp::NotEq) {
            if let (Expr::Index { object, index }, Expr::Str(literal)) = (left, right) {
                let mut chars = literal.chars();
                if let Some(ch) = chars.next() {
                    if chars.next().is_none()
                        && self.env.expr_ty(object, ctx.locals, ctx.current_class) == Ty::Str
                    {
                        let idx_code = self.emit_expr_coerced(index, &Ty::Int, ctx)?;
                        let lookup = if is_pure_integer_index(index) {
                            match object.as_ref() {
                                Expr::Var(name) if self.runtime_consts.contains(name) => format!(
                                    "C_{}.with(|c| rb_str_char_at(c.borrow().as_ref().unwrap(), {}))",
                                    sanitize(name), idx_code
                                ),
                                Expr::Var(name) if ctx.locals.get(name) == Some(&Ty::Str) => {
                                    format!("rb_str_char_at(&v_{}, {})", sanitize(name), idx_code)
                                }
                                _ => format!(
                                    "rb_str_char_at(&{}, {})",
                                    self.emit_expr(object, ctx)?, idx_code
                                ),
                            }
                        } else {
                            format!(
                                "rb_str_char_at(&{}, {})",
                                self.emit_expr(object, ctx)?,
                                idx_code
                            )
                        };
                        let cmp = if op == BinOp::Eq { "==" } else { "!=" };
                        return Ok(format!("({} {} Some({:?}))", lookup, cmp, ch));
                    }
                }
            }
        }

        // Pure integer fast-path (including Nullable(Int) arithmetic which unwraps or raises TypeError)
        let is_int_or_null_int = |t: &Ty| match t {
            Ty::Int => true,
            Ty::Nullable(inner) => **inner == Ty::Int,
            _ => false,
        };
        let is_num_or_null_num = |t: &Ty| match t {
            Ty::Int | Ty::Float => true,
            Ty::Nullable(inner) => matches!(inner.as_ref(), Ty::Int | Ty::Float),
            _ => false,
        };
        if (lty == Ty::Int && rty == Ty::Int)
            || (matches!(
                op,
                BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod | BinOp::Pow
            ) && is_int_or_null_int(&lty)
                && is_int_or_null_int(&rty))
        {
            let lc = self.emit_expr_coerced(left, &Ty::Int, ctx)?;
            let rc = self.emit_expr_coerced(right, &Ty::Int, ctx)?;
            return Ok(match op {
                BinOp::Add => format!("(({}).wrapping_add({}))", lc, rc),
                BinOp::Sub => format!("(({}).wrapping_sub({}))", lc, rc),
                BinOp::Mul => format!("(({}).wrapping_mul({}))", lc, rc),
                BinOp::Div => format!("rb_idiv({}, {})", lc, rc),
                BinOp::Mod => format!("rb_imod({}, {})", lc, rc),
                BinOp::Pow => format!("(({}).wrapping_pow(({}) as u32))", lc, rc),
                BinOp::BitAnd => format!("(({}) & ({}))", lc, rc),
                BinOp::BitOr => format!("(({}) | ({}))", lc, rc),
                BinOp::BitXor => format!("(({}) ^ ({}))", lc, rc),
                BinOp::Shl => format!("(({}) << (({}) as u32))", lc, rc),
                BinOp::Shr => format!("(({}) >> (({}) as u32))", lc, rc),
                BinOp::Eq => format!("(({}) == ({}))", lc, rc),
                BinOp::NotEq => format!("(({}) != ({}))", lc, rc),
                BinOp::Lt => format!("(({}) < ({}))", lc, rc),
                BinOp::Le => format!("(({}) <= ({}))", lc, rc),
                BinOp::Gt => format!("(({}) > ({}))", lc, rc),
                BinOp::Ge => format!("(({}) >= ({}))", lc, rc),
                BinOp::And | BinOp::Or => unreachable!(),
            });
        }

        // Pure floating-point (including mixed Int/Float and Nullable numeric arithmetic) fast-path
        if matches!(
            (&lty, &rty),
            (Ty::Float, Ty::Float) | (Ty::Int, Ty::Float) | (Ty::Float, Ty::Int)
        ) || (matches!(
            op,
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod | BinOp::Pow
        ) && is_num_or_null_num(&lty)
            && is_num_or_null_num(&rty))
        {
            let lf = self.emit_expr_coerced(left, &Ty::Float, ctx)?;
            let rf = self.emit_expr_coerced(right, &Ty::Float, ctx)?;
            return Ok(match op {
                BinOp::Add => format!("({} + {})", lf, rf),
                BinOp::Sub => format!("({} - {})", lf, rf),
                BinOp::Mul => format!("({} * {})", lf, rf),
                BinOp::Div => format!("({} / {})", lf, rf),
                BinOp::Mod => format!("rb_fmod({}, {})", lf, rf),
                BinOp::Pow => format!("({}).powf({})", lf, rf),
                BinOp::Eq => format!("({} == {})", lf, rf),
                BinOp::NotEq => format!("({} != {})", lf, rf),
                BinOp::Lt => format!("({} < {})", lf, rf),
                BinOp::Le => format!("({} <= {})", lf, rf),
                BinOp::Gt => format!("({} > {})", lf, rf),
                BinOp::Ge => format!("({} >= {})", lf, rf),
                _ => return Err("Invalid bitwise operator on Float".to_string()),
            });
        }

        // Equality on Bool / Str / typed Array / typed Hash
        if matches!(op, BinOp::Eq | BinOp::NotEq) && lty == rty && has_rust_eq(&lty) {
            let lc = self.emit_expr(left, ctx)?;
            let rc = self.emit_expr(right, ctx)?;
            return Ok(if op == BinOp::Eq {
                format!("({} == {})", lc, rc)
            } else {
                format!("({} != {})", lc, rc)
            });
        }

        // Bitwise operators when operands involve Nullable(Int) or Dynamic
        if matches!(
            op,
            BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor | BinOp::Shr | BinOp::Shl
        ) {
            let lc = self.emit_expr_coerced(left, &Ty::Int, ctx)?;
            let rc = self.emit_expr_coerced(right, &Ty::Int, ctx)?;
            let sym = match op {
                BinOp::BitAnd => "&",
                BinOp::BitOr => "|",
                BinOp::BitXor => "^",
                BinOp::Shl => "<<",
                _ => ">>",
            };
            return Ok(if matches!(op, BinOp::Shl | BinOp::Shr) {
                format!("(({}) {} (({}) as u32))", lc, sym, rc)
            } else {
                format!("(({}) {} ({}))", lc, sym, rc)
            });
        }

        // Dynamic fallback
        let ld = coerce_code(&self.emit_expr(left, ctx)?, &lty, &Ty::Dynamic);
        let rd = coerce_code(&self.emit_expr(right, ctx)?, &rty, &Ty::Dynamic);
        Ok(match op {
            BinOp::Add => format!("rr_add({}, {})", ld, rd),
            BinOp::Sub => format!("rr_sub({}, {})", ld, rd),
            BinOp::Mul => format!("rr_mul({}, {})", ld, rd),
            BinOp::Div => format!("rr_div({}, {})", ld, rd),
            BinOp::Mod => format!("rr_rem({}, {})", ld, rd),
            BinOp::Eq => format!("rr_eq(&{}, &{})", ld, rd),
            BinOp::NotEq => format!("(!rr_eq(&{}, &{}))", ld, rd),
            BinOp::Lt => format!("rr_lt(&{}, &{})", ld, rd),
            BinOp::Le => format!("rr_le(&{}, &{})", ld, rd),
            BinOp::Gt => format!("rr_lt(&{}, &{})", rd, ld),
            BinOp::Ge => format!("rr_le(&{}, &{})", rd, ld),
            _ => format!("rr_add({}, {})", ld, rd),
        })
    }

    fn emit_method_call(
        &self,
        receiver: &Expr,
        method: &str,
        args: &[Expr],
        ctx: &EmitCtx,
    ) -> Result<String, String> {
        if let Expr::Var(ns) = receiver {
            if ns == "Math" && args.len() == 1 {
                let ac = self.emit_expr_coerced(&args[0], &Ty::Float, ctx)?;
                return match method {
                    "sqrt" => Ok(format!("({}).sqrt()", ac)),
                    "sin" => Ok(format!("({}).sin()", ac)),
                    "cos" => Ok(format!("({}).cos()", ac)),
                    "tan" => Ok(format!("({}).tan()", ac)),
                    "log" => Ok(format!("({}).ln()", ac)),
                    "exp" => Ok(format!("({}).exp()", ac)),
                    "abs" => Ok(format!("({}).abs()", ac)),
                    _ => Err(format!("Unsupported Math.{}", method)),
                };
            }
            if ns == "Process" && method == "clock_gettime" {
                return Ok("rb_clock_monotonic()".to_string());
            }
            if method == "new" && self.env.classes.contains_key(ns) {
                let csig = self.env.classes.get(ns).unwrap();
                let mut cargs = Vec::new();
                if let Some(init_sig) = csig.methods.get("initialize") {
                    for (i, a) in args.iter().enumerate() {
                        cargs.push(self.emit_expr_coerced(a, &init_sig.params[i], ctx)?);
                    }
                }
                return Ok(format!(
                    "RrClass_{}::rb_new({})",
                    sanitize(ns),
                    cargs.join(", ")
                ));
            }
        }

        let rty = self.env.expr_ty(receiver, ctx.locals, ctx.current_class);
        let rcode = self.emit_expr(receiver, ctx)?;

        match (&rty, method) {
            (Ty::Int, "to_i") => Ok(rcode),
            (Ty::Float, "to_i") => Ok(format!("(({}) as i64)", rcode)),
            (Ty::Str, "to_i") => Ok(format!("{}.trim().parse::<i64>().unwrap_or(0)", rcode)),
            (Ty::Void, "to_i") => Ok(format!("{{ let _ = {}; 0i64 }}", rcode)),
            (Ty::Nullable(inner), "to_i") => {
                let some_c = match inner.as_ref() {
                    Ty::Int => "__v".to_string(),
                    Ty::Float => "(__v as i64)".to_string(),
                    Ty::Str => "__v.trim().parse::<i64>().unwrap_or(0)".to_string(),
                    _ => "0i64".to_string(),
                };
                Ok(format!(
                    "match {} {{ Some(__v) => {}, None => 0i64 }}",
                    rcode, some_c
                ))
            }
            (Ty::Dynamic, "to_i") => Ok(format!("({}).as_int()", rcode)),

            (Ty::Int, "to_f") => Ok(format!("(({}) as f64)", rcode)),
            (Ty::Float, "to_f") => Ok(rcode),
            (Ty::Str, "to_f") => Ok(format!("{}.trim().parse::<f64>().unwrap_or(0.0)", rcode)),
            (Ty::Void, "to_f") => Ok(format!("{{ let _ = {}; 0.0f64 }}", rcode)),
            (Ty::Nullable(inner), "to_f") => {
                let some_c = match inner.as_ref() {
                    Ty::Int => "(__v as f64)".to_string(),
                    Ty::Float => "__v".to_string(),
                    Ty::Str => "__v.trim().parse::<f64>().unwrap_or(0.0)".to_string(),
                    _ => "0.0f64".to_string(),
                };
                Ok(format!(
                    "match {} {{ Some(__v) => {}, None => 0.0f64 }}",
                    rcode, some_c
                ))
            }
            (Ty::Dynamic, "to_f") => Ok(format!("({}).as_float()", rcode)),

            (_, "to_s") => Ok(format_value_code(&rcode, &rty, false)),
            (Ty::Array(_), "to_a") => Ok(format!("{}.cloned_vec()", rcode)),
            (Ty::Int, "abs") | (Ty::Float, "abs") => Ok(format!("({}).abs()", rcode)),
            (Ty::Int, "even?") => Ok(format!("(({}) % 2 == 0)", rcode)),
            (Ty::Int, "odd?") => Ok(format!("(({}) % 2 != 0)", rcode)),
            (Ty::Array(_), "length") | (Ty::Array(_), "size") => Ok(format!("{}.len()", rcode)),
            (Ty::Array(elem_ty), "count") => {
                if args.is_empty() {
                    Ok(format!("{}.len()", rcode))
                } else {
                    let ac = self.emit_expr_coerced(&args[0], elem_ty, ctx)?;
                    Ok(format!("{}.count_val(&({}))", rcode, ac))
                }
            }
            (Ty::Hash(_, _), "length" | "size" | "count") => Ok(format!("{}.len()", rcode)),
            (Ty::Str, "length") | (Ty::Str, "size") => {
                Ok(format!("({}.chars().count() as i64)", rcode))
            }
            (Ty::Array(_), "empty?") | (Ty::Hash(_, _), "empty?") => {
                Ok(format!("{}.is_empty()", rcode))
            }
            (Ty::Str, "empty?") => Ok(format!("{}.is_empty()", rcode)),
            (Ty::Array(elem_ty), "first") => match elem_ty.as_ref() {
                Ty::Nullable(_) => Ok(format!("{}.first_opt()", rcode)),
                Ty::Dynamic => Ok(format!("{}.first_dyn()", rcode)),
                _ => Ok(format!("{}.first_val()", rcode)),
            },
            (Ty::Array(elem_ty), "last") => match elem_ty.as_ref() {
                Ty::Nullable(_) => Ok(format!("{}.last_opt()", rcode)),
                Ty::Dynamic => Ok(format!("{}.last_dyn()", rcode)),
                _ => Ok(format!("{}.last_val()", rcode)),
            },
            (Ty::Array(elem_ty), "push") => {
                let ac = self.emit_expr_coerced(&args[0], elem_ty, ctx)?;
                Ok(format!("{}.push({})", rcode, ac))
            }
            (Ty::Array(elem_ty), "pop") => match elem_ty.as_ref() {
                Ty::Nullable(_) => Ok(format!("{}.pop_opt()", rcode)),
                Ty::Dynamic => Ok(format!("{}.pop_dyn()", rcode)),
                _ => Ok(format!("{}.pop()", rcode)),
            },
            (Ty::Array(elem_ty), "sum") => match elem_ty.as_ref() {
                Ty::Float => Ok(format!("{}.sum_f64()", rcode)),
                Ty::Dynamic => Ok(format!("{}.sum_dyn()", rcode)),
                _ => Ok(format!("{}.sum_i64()", rcode)),
            },
            (Ty::Array(elem_ty), "min") => match elem_ty.as_ref() {
                Ty::Dynamic => Ok(format!("{}.extreme_dyn(false)", rcode)),
                _ => Ok(format!("{}.min_val()", rcode)),
            },
            (Ty::Array(elem_ty), "max") => match elem_ty.as_ref() {
                Ty::Dynamic => Ok(format!("{}.extreme_dyn(true)", rcode)),
                _ => Ok(format!("{}.max_val()", rcode)),
            },
            (Ty::Array(_), "reverse") => Ok(format!("{}.reversed()", rcode)),
            (Ty::Str, "reverse") => Ok(format!("{}.chars().rev().collect::<String>()", rcode)),
            (Ty::Str, "upcase") => Ok(format!("{}.to_uppercase()", rcode)),
            (Ty::Str, "downcase") => Ok(format!("{}.to_lowercase()", rcode)),
            (Ty::Array(elem_ty), "include?") => {
                let ac = self.emit_expr_coerced(&args[0], elem_ty, ctx)?;
                Ok(format!("{}.contains_val(&({}))", rcode, ac))
            }
            (Ty::Hash(kty, _), "key?" | "has_key?" | "include?" | "member?") => {
                if **kty == Ty::Str {
                    let kref = self.emit_str_key_ref(&args[0], ctx)?;
                    Ok(format!("{}.contains_str({})", rcode, kref))
                } else {
                    let kc = self.emit_expr_coerced(&args[0], kty, ctx)?;
                    Ok(format!("{}.contains_key(&({}))", rcode, kc))
                }
            }
            (Ty::Hash(_, _), "keys") => Ok(format!("{}.keys()", rcode)),
            (Ty::Hash(_, _), "values") => Ok(format!("{}.values()", rcode)),
            (Ty::Hash(kty, vty), "fetch") => {
                let get_call = if **kty == Ty::Str {
                    let kref = self.emit_str_key_ref(&args[0], ctx)?;
                    if args.len() >= 2 {
                        format!("{}.get_str({})", rcode, kref)
                    } else {
                        return Ok(format!("{}.fetch_str({})", rcode, kref));
                    }
                } else {
                    let kc = self.emit_expr_coerced(&args[0], kty, ctx)?;
                    if args.len() >= 2 {
                        format!("{}.get(&({}))", rcode, kc)
                    } else {
                        return Ok(format!("{}.fetch(&({}))", rcode, kc));
                    }
                };
                let dty = self.env.expr_ty(&args[1], ctx.locals, ctx.current_class);
                let res_ty = vty.unify(&dty).finalize();
                let some_v = coerce_code("__v", vty, &res_ty);
                let def_c = self.emit_expr_coerced(&args[1], &res_ty, ctx)?;
                Ok(format!(
                    "match {} {{ Some(__v) => {}, None => {} }}",
                    get_call, some_v, def_c
                ))
            }
            (Ty::Hash(kty, vty), "delete") => {
                let raw = if **kty == Ty::Str {
                    let kref = self.emit_str_key_ref(&args[0], ctx)?;
                    format!("{}.delete_str({})", rcode, kref)
                } else {
                    let kc = self.emit_expr_coerced(&args[0], kty, ctx)?;
                    format!("{}.delete(&({}))", rcode, kc)
                };
                match vty.as_ref() {
                    Ty::Dynamic => Ok(format!("{}.unwrap_or(RrVal::Nil)", raw)),
                    Ty::Nullable(_) => Ok(format!("{}.flatten()", raw)),
                    _ => Ok(raw),
                }
            }
            (Ty::Str, "include?") => {
                let ac = self.emit_expr_coerced(&args[0], &Ty::Str, ctx)?;
                Ok(format!("{}.contains(&({}))", rcode, ac))
            }
            (Ty::Class(cname), mname) => {
                let csig = self.env.classes.get(cname).unwrap();
                let msig = csig
                    .methods
                    .get(mname)
                    .ok_or_else(|| format!("NoMethodError: '{}' on class '{}'", mname, cname))?;
                let mdef = self
                    .class_defs
                    .get(cname)
                    .and_then(|cd| cd.methods.iter().find(|m| m.name == mname))
                    .unwrap();
                let mut margs = Vec::new();
                for i in 0..mdef.params.len() {
                    if i < args.len() {
                        margs.push(self.emit_expr_coerced(&args[i], &msig.params[i], ctx)?);
                    } else if let Some(def_e) = &mdef.params[i].1 {
                        margs.push(self.emit_expr_coerced(def_e, &msig.params[i], ctx)?);
                    }
                }
                Ok(format!(
                    "{}.{}({})",
                    rcode,
                    method_ident(mname),
                    margs.join(", ")
                ))
            }
            (Ty::Nullable(inner), mname) if matches!(inner.as_ref(), Ty::Class(_)) => {
                let Ty::Class(cname) = inner.as_ref() else {
                    unreachable!()
                };
                let csig = self.env.classes.get(cname).unwrap();
                let msig = csig
                    .methods
                    .get(mname)
                    .ok_or_else(|| format!("NoMethodError: '{}' on class '{}'", mname, cname))?;
                let mdef = self
                    .class_defs
                    .get(cname)
                    .and_then(|cd| cd.methods.iter().find(|m| m.name == mname))
                    .unwrap();
                let mut margs = Vec::new();
                for i in 0..mdef.params.len() {
                    if i < args.len() {
                        margs.push(self.emit_expr_coerced(&args[i], &msig.params[i], ctx)?);
                    } else if let Some(def_e) = &mdef.params[i].1 {
                        margs.push(self.emit_expr_coerced(def_e, &msig.params[i], ctx)?);
                    }
                }
                Ok(format!(
                    "({}).expect(\"NoMethodError: undefined method for nil:NilClass\").{}({})",
                    rcode,
                    method_ident(mname),
                    margs.join(", ")
                ))
            }
            _ => Err(format!(
                "Unsupported method '{}' on inferred type '{}'",
                method, rty
            )),
        }
    }

    fn emit_str_key_ref(&self, expr: &Expr, ctx: &EmitCtx) -> Result<String, String> {
        if let Expr::Var(vname) = expr {
            if !is_constant_name(vname) && ctx.locals.get(vname) == Some(&Ty::Str) {
                return Ok(format!("&v_{}", sanitize(vname)));
            }
        }
        let kc = self.emit_expr_coerced(expr, &Ty::Str, ctx)?;
        Ok(format!("&({})", kc))
    }
}

struct EmitCtx<'a> {
    current_class: Option<&'a str>,
    is_top_level: bool,
    locals: &'a HashMap<String, Ty>,
    ret_ty: &'a Ty,
}

fn has_rust_eq(ty: &Ty) -> bool {
    match ty {
        Ty::Int | Ty::Float | Ty::Bool | Ty::Str | Ty::Void | Ty::Dynamic => true,
        Ty::Nullable(inner) | Ty::Array(inner) => has_rust_eq(inner),
        Ty::Hash(k, v) => has_rust_eq(k) && has_rust_eq(v),
        _ => false,
    }
}

fn is_copy_ty(ty: &Ty) -> bool {
    match ty {
        Ty::Int | Ty::Float | Ty::Bool | Ty::Void => true,
        Ty::Nullable(inner) => is_copy_ty(inner),
        _ => false,
    }
}

// These expressions cannot reassign the receiver while its index or value is evaluated.
fn is_simple_expr(expr: &Expr) -> bool {
    matches!(
        expr,
        Expr::Var(_) | Expr::Int(_) | Expr::Float(_) | Expr::Bool(_) | Expr::Nil | Expr::Str(_)
    )
}

// Integer arithmetic cannot reassign a String while its index is evaluated.
fn is_pure_integer_index(expr: &Expr) -> bool {
    match expr {
        Expr::Int(_) | Expr::Var(_) => true,
        Expr::Unary { expr, .. } => is_pure_integer_index(expr),
        Expr::Binary { left, right, .. } => {
            is_pure_integer_index(left) && is_pure_integer_index(right)
        }
        Expr::Ternary {
            cond,
            then_expr,
            else_expr,
        } => {
            is_pure_integer_index(cond)
                && is_pure_integer_index(then_expr)
                && is_pure_integer_index(else_expr)
        }
        _ => false,
    }
}

fn rust_ty(ty: &Ty) -> String {
    match ty {
        Ty::Void | Ty::Unknown => "()".to_string(),
        Ty::Int => "i64".to_string(),
        Ty::Float => "f64".to_string(),
        Ty::Bool => "bool".to_string(),
        Ty::Str => "String".to_string(),
        Ty::Nullable(inner) => format!("Option<{}>", rust_ty(inner)),
        Ty::Array(inner) => format!("RrVec<{}>", rust_ty(inner)),
        Ty::Hash(k, v) => format!("RrHash<{}, {}>", rust_ty(k), rust_ty(v)),
        Ty::Class(c) => format!("Rc<RrClass_{}>", sanitize(c)),
        Ty::Dynamic => "RrVal".to_string(),
    }
}

fn default_expr(ty: &Ty) -> String {
    match ty {
        Ty::Void | Ty::Unknown => "()".to_string(),
        Ty::Int => "0i64".to_string(),
        Ty::Float => "0.0f64".to_string(),
        Ty::Bool => "false".to_string(),
        Ty::Str => "String::new()".to_string(),
        Ty::Nullable(_) => "None".to_string(),
        Ty::Array(inner) => format!("RrVec::<{}>::from_vec(Vec::new())", rust_ty(inner)),
        Ty::Hash(k, v) => format!("RrHash::<{}, {}>::with_capacity(0)", rust_ty(k), rust_ty(v)),
        Ty::Class(c) => format!("RrClass_{}::__empty()", sanitize(c)),
        Ty::Dynamic => "RrVal::Nil".to_string(),
    }
}

fn coerce_code(code: &str, from: &Ty, to: &Ty) -> String {
    if from == to {
        return code.to_string();
    }
    match (from, to) {
        (Ty::Int, Ty::Float) => format!("(({}) as f64)", code),

        // Coercions into Nullable<T> (`Option<T>`)
        (Ty::Void, Ty::Nullable(_)) => format!("{{ let _ = {}; None }}", code),
        (Ty::Nullable(a), Ty::Nullable(b)) => {
            format!("({}).map(|__v| {})", code, coerce_code("__v", a, b))
        }
        (src, Ty::Nullable(inner)) => {
            format!("Some({})", coerce_code(code, src, inner))
        }

        // Coercions out of Nullable<T> into concrete T (panics if nil at runtime, matching TypeError)
        (Ty::Nullable(inner), dst) if *dst != Ty::Dynamic => {
            let unwrapped = format!("({}).expect(\"TypeError: unexpected nil\")", code);
            coerce_code(&unwrapped, inner, dst)
        }

        // Coercions into Dynamic (`RrVal`)
        (Ty::Int, Ty::Dynamic) => format!("RrVal::Int({})", code),
        (Ty::Float, Ty::Dynamic) => format!("RrVal::Float({})", code),
        (Ty::Bool, Ty::Dynamic) => format!("RrVal::Bool({})", code),
        (Ty::Str, Ty::Dynamic) => format!("RrVal::Str({})", code),
        (Ty::Void, Ty::Dynamic) => format!("{{ let _ = {}; RrVal::Nil }}", code),
        (Ty::Nullable(inner), Ty::Dynamic) => format!(
            "match {} {{ Some(__v) => {}, None => RrVal::Nil }}",
            code,
            coerce_code("__v", inner, &Ty::Dynamic)
        ),
        (Ty::Class(_), Ty::Dynamic) => format!("RrVal::Obj({})", code),
        (Ty::Array(_), Ty::Dynamic) => format!("RrVal::Obj(Rc::new({}))", code),
        (Ty::Hash(_, _), Ty::Dynamic) => format!("RrVal::Obj(Rc::new({}))", code),

        // Coercions from Dynamic (`RrVal`)
        (Ty::Dynamic, Ty::Int) => format!("({}).require_int()", code),
        (Ty::Dynamic, Ty::Float) => format!("({}).as_float()", code),
        (Ty::Dynamic, Ty::Bool) => format!("({}).is_truthy()", code),
        (Ty::Dynamic, Ty::Str) => format!("({}).to_ruby_str()", code),
        _ => code.to_string(),
    }
}

fn format_value_code(code: &str, ty: &Ty, inspect: bool) -> String {
    match (ty, inspect) {
        (Ty::Int, _) => format!("({}).to_string()", code),
        (Ty::Bool, _) => format!("({}).to_string()", code),
        (Ty::Float, _) => format!("rb_fmt_f64({})", code),
        (Ty::Str, false) => code.to_string(),
        (Ty::Str, true) => format!("format!(\"{{:?}}\", {})", code),
        (Ty::Void, false) => format!("{{ let _ = {}; String::new() }}", code),
        (Ty::Void, true) => format!("{{ let _ = {}; \"nil\".to_string() }}", code),
        (Ty::Nullable(inner), false) => format!(
            "match {} {{ Some(__v) => {}, None => String::new() }}",
            code,
            format_value_code("__v", inner, false)
        ),
        (Ty::Nullable(inner), true) => format!(
            "match {} {{ Some(__v) => {}, None => \"nil\".to_string() }}",
            code,
            format_value_code("__v", inner, true)
        ),
        (Ty::Array(_), _) => format!("{}.format_ruby()", code),
        (Ty::Hash(_, _), _) => format!("{}.format_ruby()", code),
        (Ty::Class(c), _) => format!("{{ let _ = {}; \"#<{}>\".to_string() }}", code, c),
        (Ty::Dynamic, false) => format!("({}).to_ruby_str()", code),
        (Ty::Dynamic, true) => format!("({}).to_inspect_str()", code),
        (Ty::Unknown, _) => format!("{{ let _ = {}; String::new() }}", code),
    }
}

fn sanitize(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 2);
    for c in name.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            out.push(c);
        } else if c == '?' {
            out.push_str("_q");
        } else if c == '!' {
            out.push_str("_bang");
        } else if c == '=' {
            out.push_str("_set");
        }
    }
    out
}

fn method_ident(name: &str) -> String {
    if let Some(stripped) = name.strip_suffix('=') {
        format!("m_set_{}", sanitize(stripped))
    } else {
        format!("m_{}", sanitize(name))
    }
}

fn fmt_f64_lit(v: f64) -> String {
    let s = format!("{:?}", v);
    if !s.contains('.') && !s.contains('e') && !s.contains('E') {
        format!("{}.0f64", s)
    } else {
        format!("{}f64", s)
    }
}

fn ends_with_return(stmts: &[Stmt]) -> bool {
    matches!(stmts.last(), Some(Stmt::Return(_)))
}

fn eval_scalar_const(expr: &Expr, known: &HashMap<String, ScalarConst>) -> Option<ScalarConst> {
    match expr {
        Expr::Int(i) => Some(ScalarConst::Int(*i)),
        Expr::Float(f) => Some(ScalarConst::Float(*f)),
        Expr::Bool(b) => Some(ScalarConst::Bool(*b)),
        Expr::Var(name) => known.get(name).cloned(),
        Expr::Unary {
            op: UnOp::Neg,
            expr: inner,
        } => match eval_scalar_const(inner, known)? {
            ScalarConst::Int(i) => Some(ScalarConst::Int(-i)),
            ScalarConst::Float(f) => Some(ScalarConst::Float(-f)),
            ScalarConst::Bool(_) => None,
        },
        Expr::Binary { op, left, right } => {
            let l = eval_scalar_const(left, known)?;
            let r = eval_scalar_const(right, known)?;
            match (l, r) {
                (ScalarConst::Int(a), ScalarConst::Int(b)) => match op {
                    BinOp::Add => Some(ScalarConst::Int(a.wrapping_add(b))),
                    BinOp::Sub => Some(ScalarConst::Int(a.wrapping_sub(b))),
                    BinOp::Mul => Some(ScalarConst::Int(a.wrapping_mul(b))),
                    BinOp::Shl => Some(ScalarConst::Int(a << (b as u32))),
                    _ => None,
                },
                (a, b) => {
                    let af = match a {
                        ScalarConst::Float(f) => f,
                        ScalarConst::Int(i) => i as f64,
                        ScalarConst::Bool(_) => return None,
                    };
                    let bf = match b {
                        ScalarConst::Float(f) => f,
                        ScalarConst::Int(i) => i as f64,
                        ScalarConst::Bool(_) => return None,
                    };
                    match op {
                        BinOp::Add => Some(ScalarConst::Float(af + bf)),
                        BinOp::Sub => Some(ScalarConst::Float(af - bf)),
                        BinOp::Mul => Some(ScalarConst::Float(af * bf)),
                        BinOp::Div => Some(ScalarConst::Float(af / bf)),
                        _ => None,
                    }
                }
            }
        }
        _ => None,
    }
}

/// Compiles generated Rust source code into a native optimized binary using `rustc`.
pub fn invoke_rustc(rs_path: &std::path::Path, bin_path: &std::path::Path) -> Result<(), String> {
    let output = Command::new("rustc")
        .arg("--edition=2021")
        .arg("-C")
        .arg("opt-level=3")
        .arg("-C")
        .arg("codegen-units=1")
        .arg("-C")
        .arg("target-cpu=native")
        .arg("-o")
        .arg(bin_path)
        .arg(rs_path)
        .output()
        .map_err(|e| format!("Failed to invoke rustc: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("rustc compilation failed:\n{}", stderr));
    }
    Ok(())
}

const RUST_RUNTIME_PRELUDE: &str = r#"// Auto-generated by RubyRust AOT Native Compiler
#![allow(
    unused_mut,
    unused_variables,
    unused_imports,
    unused_assignments,
    non_snake_case,
    non_camel_case_types,
    dead_code,
    unused_parens,
    unreachable_code
)]

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::Instant;

thread_local! {
    static RR_STDOUT: RefCell<std::io::BufWriter<std::io::Stdout>> =
        RefCell::new(std::io::BufWriter::new(std::io::stdout()));
}

#[inline]
fn rb_write_text(text: &str, newline: bool) {
    RR_STDOUT.with(|w| {
        let mut w = w.borrow_mut();
        w.write_all(text.as_bytes()).expect("stdout write failed");
        if newline {
            w.write_all(b"\n").expect("stdout write failed");
        }
    });
}

fn rb_flush_stdout() {
    RR_STDOUT.with(|w| {
        w.borrow_mut().flush().expect("stdout flush failed");
    });
}

trait RubyObj {
    fn rb_str(&self) -> String;
    fn rb_inspect(&self) -> String;
    fn rb_id(&self) -> usize;
}

trait RubyKey: Clone {
    fn rk_eq(&self, other: &Self) -> bool;
    fn rk_hash<H: Hasher>(&self, state: &mut H);
}

impl RubyKey for i64 {
    #[inline(always)]
    fn rk_eq(&self, other: &Self) -> bool { *self == *other }
    #[inline(always)]
    fn rk_hash<H: Hasher>(&self, state: &mut H) { self.hash(state); }
}
impl RubyKey for bool {
    #[inline(always)]
    fn rk_eq(&self, other: &Self) -> bool { *self == *other }
    #[inline(always)]
    fn rk_hash<H: Hasher>(&self, state: &mut H) { self.hash(state); }
}
impl RubyKey for () {
    #[inline(always)]
    fn rk_eq(&self, _other: &Self) -> bool { true }
    #[inline(always)]
    fn rk_hash<H: Hasher>(&self, state: &mut H) { 0u8.hash(state); }
}
impl RubyKey for f64 {
    #[inline(always)]
    fn rk_eq(&self, other: &Self) -> bool {
        let a = if *self == 0.0 { 0.0f64.to_bits() } else { self.to_bits() };
        let b = if *other == 0.0 { 0.0f64.to_bits() } else { other.to_bits() };
        a == b
    }
    #[inline(always)]
    fn rk_hash<H: Hasher>(&self, state: &mut H) {
        let bits = if *self == 0.0 { 0.0f64.to_bits() } else { self.to_bits() };
        bits.hash(state);
    }
}
impl RubyKey for String {
    #[inline(always)]
    fn rk_eq(&self, other: &Self) -> bool { self == other }
    #[inline(always)]
    fn rk_hash<H: Hasher>(&self, state: &mut H) { self.as_str().hash(state); }
}
impl<T: RubyKey> RubyKey for Option<T> {
    #[inline(always)]
    fn rk_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Some(a), Some(b)) => a.rk_eq(b),
            (None, None) => true,
            _ => false,
        }
    }
    #[inline(always)]
    fn rk_hash<H: Hasher>(&self, state: &mut H) {
        match self {
            Some(v) => { 1u8.hash(state); v.rk_hash(state); }
            None => { 0u8.hash(state); }
        }
    }
}
impl RubyKey for RrVal {
    fn rk_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (RrVal::Int(a), RrVal::Int(b)) => a == b,
            (RrVal::Float(a), RrVal::Float(b)) => a.rk_eq(b),
            (RrVal::Bool(a), RrVal::Bool(b)) => a == b,
            (RrVal::Nil, RrVal::Nil) => true,
            (RrVal::Str(a), RrVal::Str(b)) => a == b,
            (RrVal::Obj(a), RrVal::Obj(b)) => a.rb_id() == b.rb_id(),
            _ => false,
        }
    }
    fn rk_hash<H: Hasher>(&self, state: &mut H) {
        match self {
            RrVal::Int(i) => { 1u8.hash(state); i.hash(state); }
            RrVal::Float(f) => { 2u8.hash(state); f.rk_hash(state); }
            RrVal::Bool(b) => { 3u8.hash(state); b.hash(state); }
            RrVal::Nil => { 4u8.hash(state); }
            RrVal::Str(s) => { 5u8.hash(state); s.as_str().hash(state); }
            RrVal::Obj(o) => { 6u8.hash(state); o.rb_id().hash(state); }
        }
    }
}

#[derive(Clone)]
struct RrKey<K>(K);

impl<K: RubyKey> PartialEq for RrKey<K> {
    #[inline(always)]
    fn eq(&self, other: &Self) -> bool {
        self.0.rk_eq(&other.0)
    }
}
impl<K: RubyKey> Eq for RrKey<K> {}
impl<K: RubyKey> Hash for RrKey<K> {
    #[inline(always)]
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.rk_hash(state);
    }
}
impl std::borrow::Borrow<str> for RrKey<String> {
    #[inline(always)]
    fn borrow(&self) -> &str {
        self.0.as_str()
    }
}

struct RrHashInner<K, V> {
    map: HashMap<RrKey<K>, usize>,
    entries: Vec<Option<(K, V)>>,
    len: usize,
}

#[derive(Clone)]
struct RrHash<K, V>(Rc<RefCell<RrHashInner<K, V>>>);

impl<K: RubyKey, V: Clone> RrHash<K, V> {
    #[inline]
    fn with_capacity(cap: usize) -> Self {
        Self(Rc::new(RefCell::new(RrHashInner {
            map: HashMap::with_capacity(cap),
            entries: Vec::with_capacity(cap),
            len: 0,
        })))
    }

    #[inline(always)]
    fn len(&self) -> i64 {
        self.0.borrow().len as i64
    }

    #[inline(always)]
    fn is_empty(&self) -> bool {
        self.0.borrow().len == 0
    }

    #[inline]
    fn get(&self, k: &K) -> Option<V> {
        let b = self.0.borrow();
        let slot = *b.map.get(&RrKey(k.clone()))?;
        b.entries[slot].as_ref().map(|(_, v)| v.clone())
    }

    #[inline]
    fn set(&self, k: K, v: V) {
        let mut b = self.0.borrow_mut();
        let rk = RrKey(k.clone());
        if let Some(&slot) = b.map.get(&rk) {
            if let Some(pair) = &mut b.entries[slot] {
                pair.1 = v;
                return;
            }
        }
        let slot = b.entries.len();
        b.entries.push(Some((k, v)));
        b.map.insert(rk, slot);
        b.len += 1;
    }

    #[inline]
    fn contains_key(&self, k: &K) -> bool {
        self.0.borrow().map.contains_key(&RrKey(k.clone()))
    }

    fn fetch(&self, k: &K) -> V {
        self.get(k).expect("KeyError: key not found")
    }

    fn delete(&self, k: &K) -> Option<V> {
        let mut b = self.0.borrow_mut();
        let slot = b.map.remove(&RrKey(k.clone()))?;
        let old = b.entries[slot].take();
        if old.is_some() {
            b.len -= 1;
        }
        old.map(|(_, v)| v)
    }

    fn keys(&self) -> RrVec<K> {
        let b = self.0.borrow();
        let ks = b.entries.iter().flatten().map(|(k, _)| k.clone()).collect();
        RrVec::from_vec(ks)
    }

    fn values(&self) -> RrVec<V> {
        let b = self.0.borrow();
        let vs = b.entries.iter().flatten().map(|(_, v)| v.clone()).collect();
        RrVec::from_vec(vs)
    }
}

impl<V: Clone> RrHash<String, V> {
    #[inline]
    fn get_str(&self, k: &str) -> Option<V> {
        let b = self.0.borrow();
        let slot = *b.map.get(k)?;
        b.entries[slot].as_ref().map(|(_, v)| v.clone())
    }

    #[inline]
    fn set_str(&self, k: &str, v: V) {
        let mut b = self.0.borrow_mut();
        if let Some(&slot) = b.map.get(k) {
            if let Some(pair) = &mut b.entries[slot] {
                pair.1 = v;
                return;
            }
        }
        let owned = k.to_string();
        let slot = b.entries.len();
        b.entries.push(Some((owned.clone(), v)));
        b.map.insert(RrKey(owned), slot);
        b.len += 1;
    }

    #[inline]
    fn contains_str(&self, k: &str) -> bool {
        self.0.borrow().map.contains_key(k)
    }

    fn fetch_str(&self, k: &str) -> V {
        self.get_str(k).expect("KeyError: key not found")
    }

    fn delete_str(&self, k: &str) -> Option<V> {
        let mut b = self.0.borrow_mut();
        let slot = b.map.remove(k)?;
        let old = b.entries[slot].take();
        if old.is_some() {
            b.len -= 1;
        }
        old.map(|(_, v)| v)
    }
}

impl<K: RubyKey, V: Clone + PartialEq> PartialEq for RrHash<K, V> {
    fn eq(&self, other: &Self) -> bool {
        let ba = self.0.borrow();
        let bb = other.0.borrow();
        if ba.len != bb.len {
            return false;
        }
        for (ka, va) in ba.entries.iter().flatten() {
            let Some(&slot) = bb.map.get(&RrKey(ka.clone())) else {
                return false;
            };
            let Some((_, vb)) = &bb.entries[slot] else {
                return false;
            };
            if va != vb {
                return false;
            }
        }
        true
    }
}

impl<K: Clone + RubyDisplayElem, V: Clone + RubyDisplayElem> RrHash<K, V> {
    fn format_ruby(&self) -> String {
        let b = self.0.borrow();
        let parts: Vec<String> = b
            .entries
            .iter()
            .flatten()
            .map(|(k, v)| format!("{}=>{}", k.rb_inspect(), v.rb_inspect()))
            .collect();
        format!("{{{}}}", parts.join(", "))
    }
}

impl<K: Clone + RubyDisplayElem, V: Clone + RubyDisplayElem> RubyDisplayElem for RrHash<K, V> {
    fn rb_inspect(&self) -> String {
        self.format_ruby()
    }
}

impl<K: Clone + RubyDisplayElem + 'static, V: Clone + RubyDisplayElem + 'static> RubyObj
    for RrHash<K, V>
{
    fn rb_str(&self) -> String {
        self.format_ruby()
    }
    fn rb_inspect(&self) -> String {
        self.format_ruby()
    }
    fn rb_id(&self) -> usize {
        Rc::as_ptr(&self.0) as usize
    }
}

#[derive(Clone)]
struct RrVec<T>(Rc<RefCell<Vec<T>>>);

impl<T: Clone + PartialEq> PartialEq for RrVec<T> {
    fn eq(&self, other: &Self) -> bool {
        *self.0.borrow() == *other.0.borrow()
    }
}

impl<T: RubyKey> RubyKey for RrVec<T> {
    fn rk_eq(&self, other: &Self) -> bool {
        let ba = self.0.borrow();
        let bb = other.0.borrow();
        ba.len() == bb.len() && ba.iter().zip(bb.iter()).all(|(x, y)| x.rk_eq(y))
    }
    fn rk_hash<H: Hasher>(&self, state: &mut H) {
        let b = self.0.borrow();
        b.len().hash(state);
        for x in b.iter() {
            x.rk_hash(state);
        }
    }
}

impl<T: Clone> RrVec<T> {
    #[inline(always)]
    fn from_vec(v: Vec<T>) -> Self {
        Self(Rc::new(RefCell::new(v)))
    }

    #[inline(always)]
    fn fill(len: i64, val: T) -> Self {
        Self(Rc::new(RefCell::new(vec![val; len.max(0) as usize])))
    }

    #[inline]
    fn cloned_vec(&self) -> Self {
        Self::from_vec(self.0.borrow().clone())
    }

    #[inline]
    fn concat(&self, other: &Self) -> Self {
        let mut out = self.0.borrow().clone();
        out.extend(other.0.borrow().iter().cloned());
        Self::from_vec(out)
    }

    #[inline(always)]
    fn len(&self) -> i64 {
        self.0.borrow().len() as i64
    }

    #[inline(always)]
    fn is_empty(&self) -> bool {
        self.0.borrow().is_empty()
    }

    #[inline]
    fn first_val(&self) -> Option<T> {
        self.0.borrow().first().cloned()
    }

    #[inline]
    fn last_val(&self) -> Option<T> {
        self.0.borrow().last().cloned()
    }

    #[inline(always)]
    fn get(&self, idx: i64) -> T {
        let b = self.0.borrow();
        let i = if idx >= 0 {
            idx as usize
        } else {
            (b.len() as i64 + idx) as usize
        };
        b[i].clone()
    }

    #[inline(always)]
    fn set(&self, idx: i64, val: T) {
        let mut b = self.0.borrow_mut();
        let i = if idx >= 0 {
            idx as usize
        } else {
            (b.len() as i64 + idx) as usize
        };
        if i < b.len() {
            b[i] = val;
        } else if i == b.len() {
            b.push(val);
        } else {
            panic!("IndexError: dense array out-of-bounds gap write at {}", idx);
        }
    }

    #[inline(always)]
    fn push(&self, val: T) -> Self {
        self.0.borrow_mut().push(val);
        self.clone()
    }

    #[inline(always)]
    fn pop(&self) -> T {
        self.0.borrow_mut().pop().expect("pop on empty Array")
    }

    #[inline]
    fn reversed(&self) -> Self {
        let mut v = self.0.borrow().clone();
        v.reverse();
        Self::from_vec(v)
    }
}

impl<T: Clone> RrVec<Option<T>> {
    #[inline]
    fn get_opt(&self, idx: i64) -> Option<T> {
        let b = self.0.borrow();
        let ridx = if idx < 0 { b.len() as i64 + idx } else { idx };
        if ridx < 0 {
            None
        } else {
            b.get(ridx as usize).cloned().flatten()
        }
    }

    #[inline]
    fn set_opt(&self, idx: i64, val: Option<T>) {
        let mut b = self.0.borrow_mut();
        let ridx = if idx < 0 { b.len() as i64 + idx } else { idx };
        assert!(ridx >= 0, "IndexError: index {} too small for array", idx);
        let u = ridx as usize;
        if u < b.len() {
            b[u] = val;
        } else {
            if u > b.len() {
                b.resize(u, None);
            }
            b.push(val);
        }
    }

    #[inline]
    fn pop_opt(&self) -> Option<T> {
        self.0.borrow_mut().pop().flatten()
    }

    #[inline]
    fn first_opt(&self) -> Option<T> {
        self.0.borrow().first().cloned().flatten()
    }

    #[inline]
    fn last_opt(&self) -> Option<T> {
        self.0.borrow().last().cloned().flatten()
    }
}

impl RrVec<RrVal> {
    #[inline]
    fn get_dyn(&self, idx: i64) -> RrVal {
        let b = self.0.borrow();
        let ridx = if idx < 0 { b.len() as i64 + idx } else { idx };
        if ridx < 0 {
            RrVal::Nil
        } else {
            b.get(ridx as usize).cloned().unwrap_or(RrVal::Nil)
        }
    }

    #[inline]
    fn set_dyn(&self, idx: i64, val: RrVal) {
        let mut b = self.0.borrow_mut();
        let ridx = if idx < 0 { b.len() as i64 + idx } else { idx };
        assert!(ridx >= 0, "IndexError: index {} too small for array", idx);
        let u = ridx as usize;
        if u < b.len() {
            b[u] = val;
        } else {
            if u > b.len() {
                b.resize(u, RrVal::Nil);
            }
            b.push(val);
        }
    }

    #[inline]
    fn pop_dyn(&self) -> RrVal {
        self.0.borrow_mut().pop().unwrap_or(RrVal::Nil)
    }

    #[inline]
    fn first_dyn(&self) -> RrVal {
        self.0.borrow().first().cloned().unwrap_or(RrVal::Nil)
    }

    #[inline]
    fn last_dyn(&self) -> RrVal {
        self.0.borrow().last().cloned().unwrap_or(RrVal::Nil)
    }

    fn sum_dyn(&self) -> RrVal {
        self.0.borrow().iter().cloned().fold(RrVal::Int(0), rr_add)
    }

    fn extreme_dyn(&self, want_max: bool) -> RrVal {
        let b = self.0.borrow();
        let Some(mut best) = b.first().cloned() else {
            return RrVal::Nil;
        };
        for item in &b[1..] {
            let take = if want_max {
                rr_lt(&best, item)
            } else {
                rr_lt(item, &best)
            };
            if take {
                best = item.clone();
            }
        }
        best
    }
}

impl RrVec<i64> {
    #[inline]
    fn sum_i64(&self) -> i64 {
        self.0.borrow().iter().copied().sum()
    }
}

impl RrVec<Option<i64>> {
    #[inline]
    fn sum_i64(&self) -> i64 {
        self.0.borrow()
            .iter()
            .map(|x| x.expect("TypeError: nil can't be coerced into Integer"))
            .sum()
    }
}

impl RrVec<f64> {
    #[inline]
    fn sum_f64(&self) -> f64 {
        self.0.borrow().iter().copied().sum()
    }
}

impl RrVec<Option<f64>> {
    #[inline]
    fn sum_f64(&self) -> f64 {
        self.0.borrow()
            .iter()
            .map(|x| x.expect("TypeError: nil can't be coerced into Float"))
            .sum()
    }
}

impl<T: Clone + PartialOrd> RrVec<T> {
    #[inline]
    fn min_val(&self) -> T {
        let b = self.0.borrow();
        let mut best = b[0].clone();
        for x in &b[1..] {
            if *x < best {
                best = x.clone();
            }
        }
        best
    }

    #[inline]
    fn max_val(&self) -> T {
        let b = self.0.borrow();
        let mut best = b[0].clone();
        for x in &b[1..] {
            if *x > best {
                best = x.clone();
            }
        }
        best
    }
}

impl<T: Clone + PartialEq> RrVec<T> {
    #[inline]
    fn contains_val(&self, needle: &T) -> bool {
        self.0.borrow().iter().any(|x| x == needle)
    }

    #[inline]
    fn count_val(&self, needle: &T) -> i64 {
        self.0.borrow().iter().filter(|&x| x == needle).count() as i64
    }
}

trait RubyDisplayElem {
    fn rb_inspect(&self) -> String;
}
impl RubyDisplayElem for i64 {
    fn rb_inspect(&self) -> String { self.to_string() }
}
impl RubyDisplayElem for f64 {
    fn rb_inspect(&self) -> String { rb_fmt_f64(*self) }
}
impl RubyDisplayElem for bool {
    fn rb_inspect(&self) -> String { self.to_string() }
}
impl RubyDisplayElem for String {
    fn rb_inspect(&self) -> String { format!("{:?}", self) }
}
impl RubyDisplayElem for () {
    fn rb_inspect(&self) -> String { "nil".to_string() }
}
impl<T: RubyDisplayElem> RubyDisplayElem for Option<T> {
    fn rb_inspect(&self) -> String {
        match self {
            Some(v) => v.rb_inspect(),
            None => "nil".to_string(),
        }
    }
}
impl RubyDisplayElem for RrVal {
    fn rb_inspect(&self) -> String { self.to_inspect_str() }
}
impl<T: Clone + RubyDisplayElem> RubyDisplayElem for RrVec<T> {
    fn rb_inspect(&self) -> String { self.format_ruby() }
}

impl<T: Clone + RubyDisplayElem> RrVec<T> {
    fn format_ruby(&self) -> String {
        let b = self.0.borrow();
        let parts: Vec<String> = b.iter().map(|x| x.rb_inspect()).collect();
        format!("[{}]", parts.join(", "))
    }
}

impl<T: Clone + RubyDisplayElem + 'static> RubyObj for RrVec<T> {
    fn rb_str(&self) -> String {
        self.format_ruby()
    }
    fn rb_inspect(&self) -> String {
        self.format_ruby()
    }
    fn rb_id(&self) -> usize {
        Rc::as_ptr(&self.0) as usize
    }
}

#[derive(Clone)]
enum RrVal {
    Int(i64),
    Float(f64),
    Bool(bool),
    Nil,
    Str(String),
    Obj(Rc<dyn RubyObj>),
}

impl PartialEq for RrVal {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (RrVal::Int(a), RrVal::Int(b)) => a == b,
            (RrVal::Float(a), RrVal::Float(b)) => a == b,
            (RrVal::Int(a), RrVal::Float(b)) => (*a as f64) == *b,
            (RrVal::Float(a), RrVal::Int(b)) => *a == (*b as f64),
            (RrVal::Bool(a), RrVal::Bool(b)) => a == b,
            (RrVal::Nil, RrVal::Nil) => true,
            (RrVal::Str(a), RrVal::Str(b)) => a == b,
            (RrVal::Obj(a), RrVal::Obj(b)) => a.rb_id() == b.rb_id(),
            _ => false,
        }
    }
}

impl RrVal {
    #[inline(always)]
    fn is_truthy(&self) -> bool {
        !matches!(self, RrVal::Bool(false) | RrVal::Nil)
    }
    #[inline(always)]
    fn require_int(&self) -> i64 {
        match self {
            RrVal::Int(i) => *i,
            _ => panic!("TypeError: expected Integer"),
        }
    }
    #[inline(always)]
    fn as_int(&self) -> i64 {
        match self {
            RrVal::Int(i) => *i,
            RrVal::Float(f) => *f as i64,
            _ => 0,
        }
    }
    #[inline(always)]
    fn as_float(&self) -> f64 {
        match self {
            RrVal::Float(f) => *f,
            RrVal::Int(i) => *i as f64,
            _ => 0.0,
        }
    }
    fn to_ruby_str(&self) -> String {
        match self {
            RrVal::Int(i) => i.to_string(),
            RrVal::Float(f) => rb_fmt_f64(*f),
            RrVal::Bool(b) => b.to_string(),
            RrVal::Nil => String::new(),
            RrVal::Str(s) => s.clone(),
            RrVal::Obj(o) => o.rb_str(),
        }
    }
    fn to_inspect_str(&self) -> String {
        match self {
            RrVal::Nil => "nil".to_string(),
            RrVal::Str(s) => format!("{:?}", s),
            RrVal::Obj(o) => o.rb_inspect(),
            other => other.to_ruby_str(),
        }
    }
}

#[inline(always)]
fn rb_idiv(a: i64, b: i64) -> i64 {
    let d = a / b;
    let r = a % b;
    if r != 0 && ((r < 0) != (b < 0)) { d - 1 } else { d }
}

#[inline(always)]
fn rb_imod(a: i64, b: i64) -> i64 {
    let r = a % b;
    if r != 0 && ((r < 0) != (b < 0)) { r + b } else { r }
}

#[inline(always)]
fn rb_fmod(a: f64, b: f64) -> f64 {
    let r = a % b;
    if r != 0.0 && ((r < 0.0) != (b < 0.0)) { r + b } else { r }
}

#[inline]
fn rb_fmt_f64(v: f64) -> String {
    if v.is_nan() { return "NaN".to_string(); }
    if v.is_infinite() {
        return if v.is_sign_positive() { "Infinity".to_string() } else { "-Infinity".to_string() };
    }
    let s = format!("{}", v);
    if !s.contains('.') && !s.contains('e') && !s.contains('E') {
        format!("{}.0", s)
    } else {
        s
    }
}

fn rb_clock_monotonic() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

fn rb_str_char_at(s: &str, idx: i64) -> Option<char> {
    if s.is_ascii() {
        let offset = if idx >= 0 {
            usize::try_from(idx).ok()?
        } else {
            s.len().checked_sub(usize::try_from(idx.unsigned_abs()).ok()?)?
        };
        return s.as_bytes().get(offset).map(|&byte| byte as char);
    }
    if idx >= 0 {
        s.chars().nth(idx as usize)
    } else {
        s.chars().rev().nth((idx.unsigned_abs() - 1) as usize)
    }
}

fn rb_str_index(s: &str, idx: i64) -> String {
    rb_str_char_at(s, idx).map(|c| c.to_string()).unwrap_or_default()
}

fn rr_neg(v: RrVal) -> RrVal {
    match v {
        RrVal::Int(i) => RrVal::Int(-i),
        RrVal::Float(f) => RrVal::Float(-f),
        _ => RrVal::Nil,
    }
}
fn rr_add(a: RrVal, b: RrVal) -> RrVal {
    match (a, b) {
        (RrVal::Int(x), RrVal::Int(y)) => RrVal::Int(x.wrapping_add(y)),
        (RrVal::Float(x), RrVal::Float(y)) => RrVal::Float(x + y),
        (RrVal::Int(x), RrVal::Float(y)) => RrVal::Float(x as f64 + y),
        (RrVal::Float(x), RrVal::Int(y)) => RrVal::Float(x + y as f64),
        (RrVal::Str(x), RrVal::Str(y)) => RrVal::Str(format!("{}{}", x, y)),
        _ => RrVal::Nil,
    }
}
fn rr_sub(a: RrVal, b: RrVal) -> RrVal {
    match (a, b) {
        (RrVal::Int(x), RrVal::Int(y)) => RrVal::Int(x.wrapping_sub(y)),
        (x, y) => RrVal::Float(x.as_float() - y.as_float()),
    }
}
fn rr_mul(a: RrVal, b: RrVal) -> RrVal {
    match (a, b) {
        (RrVal::Int(x), RrVal::Int(y)) => RrVal::Int(x.wrapping_mul(y)),
        (x, y) => RrVal::Float(x.as_float() * y.as_float()),
    }
}
fn rr_div(a: RrVal, b: RrVal) -> RrVal {
    match (a, b) {
        (RrVal::Int(x), RrVal::Int(y)) => RrVal::Int(rb_idiv(x, y)),
        (x, y) => RrVal::Float(x.as_float() / y.as_float()),
    }
}
fn rr_rem(a: RrVal, b: RrVal) -> RrVal {
    match (a, b) {
        (RrVal::Int(x), RrVal::Int(y)) => RrVal::Int(rb_imod(x, y)),
        (x, y) => RrVal::Float(rb_fmod(x.as_float(), y.as_float())),
    }
}
fn rr_eq(a: &RrVal, b: &RrVal) -> bool {
    a == b
}
fn rr_lt(a: &RrVal, b: &RrVal) -> bool {
    match (a, b) {
        (RrVal::Int(x), RrVal::Int(y)) => x < y,
        _ => a.as_float() < b.as_float(),
    }
}
fn rr_le(a: &RrVal, b: &RrVal) -> bool {
    match (a, b) {
        (RrVal::Int(x), RrVal::Int(y)) => x <= y,
        _ => a.as_float() <= b.as_float(),
    }
}
fn rr_index(_a: &RrVal, _i: i64) -> RrVal { RrVal::Nil }

fn rb_sprintf(fmt_str: &str, args: &[RrVal]) -> String {
    let chars: Vec<char> = fmt_str.chars().collect();
    let mut out = String::with_capacity(fmt_str.len() + 16);
    let mut i = 0usize;
    let mut arg_idx = 0usize;
    while i < chars.len() {
        if chars[i] != '%' {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        i += 1;
        if i < chars.len() && chars[i] == '%' {
            out.push('%');
            i += 1;
            continue;
        }
        let mut left_align = false;
        let mut zero_pad = false;
        let mut plus_sign = false;
        while i < chars.len() {
            match chars[i] {
                '-' => { left_align = true; i += 1; }
                '0' => { zero_pad = true; i += 1; }
                '+' => { plus_sign = true; i += 1; }
                ' ' => { i += 1; }
                _ => break,
            }
        }
        let mut width: usize = 0;
        while i < chars.len() && chars[i].is_ascii_digit() {
            width = width * 10 + (chars[i] as usize - '0' as usize);
            i += 1;
        }
        let mut precision: Option<usize> = None;
        if i < chars.len() && chars[i] == '.' {
            i += 1;
            let mut p = 0usize;
            while i < chars.len() && chars[i].is_ascii_digit() {
                p = p * 10 + (chars[i] as usize - '0' as usize);
                i += 1;
            }
            precision = Some(p);
        }
        if i >= chars.len() { break; }
        let spec = chars[i];
        i += 1;
        let arg = args.get(arg_idx).cloned().unwrap_or(RrVal::Nil);
        arg_idx += 1;
        let formatted = match spec {
            'd' | 'i' => {
                let iv = arg.as_int();
                if plus_sign && iv >= 0 { format!("+{}", iv) } else { format!("{}", iv) }
            }
            'x' => format!("{:x}", arg.as_int()),
            'f' => {
                let fv = arg.as_float();
                let prec = precision.unwrap_or(6);
                if plus_sign && fv >= 0.0 { format!("+{:.*}", prec, fv) } else { format!("{:.*}", prec, fv) }
            }
            'e' => format!("{:.*e}", precision.unwrap_or(6), arg.as_float()),
            _ => arg.to_ruby_str(),
        };
        if width > formatted.len() {
            let pad = width - formatted.len();
            if left_align {
                out.push_str(&formatted);
                for _ in 0..pad { out.push(' '); }
            } else if zero_pad {
                if formatted.starts_with('-') || formatted.starts_with('+') {
                    out.push_str(&formatted[0..1]);
                    for _ in 0..pad { out.push('0'); }
                    out.push_str(&formatted[1..]);
                } else {
                    for _ in 0..pad { out.push('0'); }
                    out.push_str(&formatted);
                }
            } else {
                for _ in 0..pad { out.push(' '); }
                out.push_str(&formatted);
            }
        } else {
            out.push_str(&formatted);
        }
    }
    out
}
"#;
