@project @persistence
Feature: Project Persistence, Legacy Migration, and CAD File Verification
  As a CNC Machinist
  I want saving, reloading, migrating, and validating project files to preserve my machining setup deterministically and alert me to broken or modified files
  So that my projects remain reliable across sessions and software upgrades

  Scenario: Saving and reloading a project preserves models, sketches, setups, fixtures, and tools deterministically
    Given a project containing models, sketches, setups, fixtures, and cutting tools
    When I save the project file to disk and reload it
    Then the reloaded project preserves all models, sketches, setups, fixtures, and tools with identical deterministic output

  Scenario: Opening a legacy project file automatically migrates it to the current project format without losing setup data
    Given a legacy project file written in an older project format version
    When I open the legacy project file
    Then the project migrates automatically to the current format version with all setups, operations, and tools intact

  Scenario: Opening a corrupted project file or an unsupported future project version fails with a clear error
    Given a corrupted project file and a project file from an unsupported future format version
    When I attempt to open the corrupted project file
    And I attempt to open the unsupported future format project file
    Then opening the corrupted project file fails with a parse error
    And opening the future format project file fails with an unsupported version error

  Scenario: Validating a project warns when a referenced CAD file changed on disk and reports an error when a referenced CAD file is missing
    Given a saved project whose referenced CAD file was modified on disk and a saved project whose referenced CAD file is missing
    When I validate the saved project whose referenced CAD file was modified on disk
    And I validate the saved project whose referenced CAD file is missing
    Then project validation warns about the modified CAD file without failing
    And project validation reports an error for the missing CAD file
