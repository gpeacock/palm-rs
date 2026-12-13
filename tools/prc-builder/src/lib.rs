use std::fmt;

const DATABASE_HEADER_SIZE: usize = 78;
const RESOURCE_ENTRY_SIZE: usize = 10;
const RESOURCE_DATABASE_ATTRIBUTE: u16 = 0x0001;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct FourCC([u8; 4]);

impl FourCC {
    pub const fn new(bytes: [u8; 4]) -> Self {
        Self(bytes)
    }

    pub const fn as_bytes(&self) -> &[u8; 4] {
        &self.0
    }
}

#[derive(Debug, Eq, PartialEq)]
pub enum PrcError {
    InvalidDatabaseName,
    TooManyResources,
    DuplicateResource { resource_type: FourCC, id: u16 },
    DatabaseTooLarge,
}

impl fmt::Display for PrcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDatabaseName => {
                write!(
                    f,
                    "database name must be nonempty ASCII, contain no NUL, and fit in 31 bytes"
                )
            }
            Self::TooManyResources => write!(f, "resource count exceeds the PRC format limit"),
            Self::DuplicateResource { resource_type, id } => write!(
                f,
                "duplicate resource {:?} with ID {id}",
                resource_type.as_bytes()
            ),
            Self::DatabaseTooLarge => write!(f, "database exceeds the PRC format size limit"),
        }
    }
}

impl std::error::Error for PrcError {}

#[derive(Debug)]
struct Resource {
    resource_type: FourCC,
    id: u16,
    data: Vec<u8>,
}

#[derive(Debug)]
pub struct PrcBuilder {
    name: [u8; 32],
    database_type: FourCC,
    creator: FourCC,
    resources: Vec<Resource>,
}

impl PrcBuilder {
    pub fn new(name: &str, database_type: FourCC, creator: FourCC) -> Result<Self, PrcError> {
        if name.is_empty() || !name.is_ascii() || name.len() > 31 || name.as_bytes().contains(&0) {
            return Err(PrcError::InvalidDatabaseName);
        }

        let mut encoded_name = [0; 32];
        encoded_name[..name.len()].copy_from_slice(name.as_bytes());

        Ok(Self {
            name: encoded_name,
            database_type,
            creator,
            resources: Vec::new(),
        })
    }

    pub fn add_resource(
        &mut self,
        resource_type: FourCC,
        id: u16,
        data: impl Into<Vec<u8>>,
    ) -> Result<(), PrcError> {
        if self
            .resources
            .iter()
            .any(|resource| resource.resource_type == resource_type && resource.id == id)
        {
            return Err(PrcError::DuplicateResource { resource_type, id });
        }
        if self.resources.len() == usize::from(u16::MAX) {
            return Err(PrcError::TooManyResources);
        }

        self.resources.push(Resource {
            resource_type,
            id,
            data: data.into(),
        });
        Ok(())
    }

    pub fn build(&self) -> Result<Vec<u8>, PrcError> {
        let directory_size = self
            .resources
            .len()
            .checked_mul(RESOURCE_ENTRY_SIZE)
            .ok_or(PrcError::DatabaseTooLarge)?;
        let mut data_offset = DATABASE_HEADER_SIZE
            .checked_add(directory_size)
            .ok_or(PrcError::DatabaseTooLarge)?;
        let mut resource_offsets = Vec::with_capacity(self.resources.len());

        for resource in &self.resources {
            resource_offsets
                .push(u32::try_from(data_offset).map_err(|_| PrcError::DatabaseTooLarge)?);
            data_offset = data_offset
                .checked_add(resource.data.len())
                .ok_or(PrcError::DatabaseTooLarge)?;
            if u32::try_from(data_offset).is_err() {
                return Err(PrcError::DatabaseTooLarge);
            }
        }

        let resource_count =
            u16::try_from(self.resources.len()).map_err(|_| PrcError::TooManyResources)?;
        let mut bytes = Vec::with_capacity(data_offset);
        bytes.extend_from_slice(&self.name);

        push_u16(&mut bytes, RESOURCE_DATABASE_ATTRIBUTE); // Attributes
        push_u16(&mut bytes, 0); // Version
        push_u32(&mut bytes, 0); // Creation date
        push_u32(&mut bytes, 0); // Modification date
        push_u32(&mut bytes, 0); // Last backup date
        push_u32(&mut bytes, 0); // Modification number
        push_u32(&mut bytes, 0); // App info offset
        push_u32(&mut bytes, 0); // Sort info offset
        bytes.extend_from_slice(self.database_type.as_bytes());
        bytes.extend_from_slice(self.creator.as_bytes());
        push_u32(&mut bytes, 0); // Unique ID seed
        push_u32(&mut bytes, 0); // Next record list ID
        push_u16(&mut bytes, resource_count);

        for (resource, offset) in self.resources.iter().zip(resource_offsets) {
            bytes.extend_from_slice(resource.resource_type.as_bytes());
            push_u16(&mut bytes, resource.id);
            push_u32(&mut bytes, offset);
        }

        for resource in &self.resources {
            bytes.extend_from_slice(&resource.data);
        }

        debug_assert_eq!(bytes.len(), data_offset);
        Ok(bytes)
    }
}

fn push_u16(bytes: &mut Vec<u8>, value: u16) {
    bytes.extend_from_slice(&value.to_be_bytes());
}

fn push_u32(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend_from_slice(&value.to_be_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP_TYPE: FourCC = FourCC::new(*b"appl");
    const CREATOR: FourCC = FourCC::new(*b"TEST");
    const CODE: FourCC = FourCC::new(*b"code");
    const FORM: FourCC = FourCC::new(*b"tFRM");

    #[test]
    fn builds_header_resource_directory_and_payloads() {
        let mut builder = PrcBuilder::new("Palm Rust", APP_TYPE, CREATOR).unwrap();
        builder.add_resource(CODE, 1, vec![0x4e, 0x75]).unwrap();
        builder.add_resource(FORM, 1000, vec![1, 2, 3]).unwrap();

        let bytes = builder.build().unwrap();

        assert_eq!(
            bytes.len(),
            DATABASE_HEADER_SIZE + 2 * RESOURCE_ENTRY_SIZE + 5
        );
        assert_eq!(&bytes[..9], b"Palm Rust");
        assert_eq!(u16::from_be_bytes([bytes[32], bytes[33]]), 0x0001);
        assert_eq!(&bytes[60..64], b"appl");
        assert_eq!(&bytes[64..68], b"TEST");
        assert_eq!(u16::from_be_bytes([bytes[76], bytes[77]]), 2);

        let first = DATABASE_HEADER_SIZE;
        assert_eq!(&bytes[first..first + 4], b"code");
        assert_eq!(u16::from_be_bytes([bytes[first + 4], bytes[first + 5]]), 1);
        let first_offset = u32::from_be_bytes(bytes[first + 6..first + 10].try_into().unwrap());
        assert_eq!(
            first_offset as usize,
            DATABASE_HEADER_SIZE + 2 * RESOURCE_ENTRY_SIZE
        );

        let second = first + RESOURCE_ENTRY_SIZE;
        assert_eq!(&bytes[second..second + 4], b"tFRM");
        assert_eq!(
            u16::from_be_bytes([bytes[second + 4], bytes[second + 5]]),
            1000
        );
        let second_offset = u32::from_be_bytes(bytes[second + 6..second + 10].try_into().unwrap());
        assert_eq!(second_offset as usize, first_offset as usize + 2);
        assert_eq!(
            &bytes[first_offset as usize..second_offset as usize],
            &[0x4e, 0x75]
        );
        assert_eq!(&bytes[second_offset as usize..], &[1, 2, 3]);
    }

    #[test]
    fn rejects_invalid_database_names() {
        assert_eq!(
            PrcBuilder::new("", APP_TYPE, CREATOR).unwrap_err(),
            PrcError::InvalidDatabaseName
        );
        assert_eq!(
            PrcBuilder::new(&"x".repeat(32), APP_TYPE, CREATOR).unwrap_err(),
            PrcError::InvalidDatabaseName
        );
        assert_eq!(
            PrcBuilder::new("Palm\0Rust", APP_TYPE, CREATOR).unwrap_err(),
            PrcError::InvalidDatabaseName
        );
        assert_eq!(
            PrcBuilder::new("Palm 🦀", APP_TYPE, CREATOR).unwrap_err(),
            PrcError::InvalidDatabaseName
        );
    }

    #[test]
    fn rejects_duplicate_resource_type_and_id() {
        let mut builder = PrcBuilder::new("Palm Rust", APP_TYPE, CREATOR).unwrap();
        builder.add_resource(CODE, 1, vec![0]).unwrap();

        assert_eq!(
            builder.add_resource(CODE, 1, vec![1]),
            Err(PrcError::DuplicateResource {
                resource_type: CODE,
                id: 1
            })
        );
        assert!(builder.add_resource(FORM, 1, vec![1]).is_ok());
        assert!(builder.add_resource(CODE, 2, vec![1]).is_ok());
    }
}
