use super::Object;
use crate::Result;
use crate::writer::Writer;
use std::io::Write;

#[derive(Debug, Clone)]
pub struct Operation {
    pub operator: String,
    pub operands: Vec<Object>,
}

impl Operation {
    pub fn new(operator: &str, operands: Vec<Object>) -> Operation {
        Operation {
            operator: operator.to_string(),
            operands,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Content<Operations: AsRef<[Operation]> = Vec<Operation>> {
    pub operations: Operations,
}

impl<Operations: AsRef<[Operation]>> Content<Operations> {
    /// Encode content operations.
    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut buffer = Vec::new();
        let mut first_operation = true;
        for operation in self.operations.as_ref() {
            // Add new line after each operation except the last one.
            if first_operation {
                first_operation = false;
            } else {
                buffer.write_all(b"\n")?;
            }
            // Inline images are not indirect stream objects. A skipped image
            // from the tolerant reader cannot safely be written back.
            if operation.operator == "BI" {
                let [Object::Stream(image)] = operation.operands.as_slice() else {
                    return Err(crate::Error::InvalidInlineImage("Cannot preserve this inline image".into()));
                };
                buffer.write_all(b"BI\n")?;
                for (key, value) in &image.dict {
                    if key == b"Length" {
                        continue;
                    }
                    Writer::write_object(&mut buffer, &Object::Name(key.clone()))?;
                    buffer.write_all(b" ")?;
                    Writer::write_object(&mut buffer, value)?;
                    buffer.write_all(b"\n")?;
                }
                buffer.write_all(if image.inline_image_crlf { b"ID\r\n" } else { b"ID\n" })?;
                buffer.write_all(&image.content)?;
                buffer.write_all(b"\nEI")?;
                continue;
            }
            for operand in &operation.operands {
                Writer::write_object(&mut buffer, operand)?;
                buffer.write_all(b" ")?;
            }
            buffer.write_all(operation.operator.as_bytes())?;
        }
        Ok(buffer)
    }
}
