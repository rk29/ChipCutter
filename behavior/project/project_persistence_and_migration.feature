@project @persistence
Feature: Project Persistence, Legacy Migration, and CAD File Verification
  As a CNC Machinist
  I want saving, reloading, migrating, and validating project files to preserve my machining setup deterministically and alert me to broken or modified files
  So that my projects remain consistent across sessions and software upgrades

  Scenario: Saving and reloading a project preserves models, sketches, setups, fixtures, and tools deterministically
    Given a project containing models, sketches, setups, fixtures, and cutting tools
    When I save the project file to disk and reload it
    Then reloading the saved project preserves the configured state identically

  Scenario: Opening a legacy project file automatically migrates it to the current project format without losing setup data
    Given a legacy project file written in an older project format version
    When I open the legacy project file
    Then the project migrates automatically to the current format version with all setups, operations, and tools intact

  Scenario Outline: Opening an invalid <file_fault> project file fails with <error_kind>
    Given an invalid <file_fault> project file on disk
    When I attempt to open the invalid <file_fault> project file
    Then opening the project file fails with <error_kind>

    Examples:
      | file_fault                | error_kind                 |
      | corrupted-project-toml    | toml-parse-error           |
      | unsupported-future-schema | unsupported-schema-version |

  Scenario: Validating a project warns when a referenced CAD file changed on disk
    Given a saved project whose referenced CAD file was modified on disk
    When I validate the project
    Then project validation reports a cad-checksum-mismatch warning

  Scenario: Validating a project fails with an error when a referenced CAD file is missing
    Given a saved project whose referenced CAD file is missing on disk
    When I validate the project
    Then project validation reports a missing-model-file error
