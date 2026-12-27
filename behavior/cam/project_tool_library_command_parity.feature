@cam @tools @presets
Feature: Project Tool Library and Cutting Preset Command Parity
  As a CNC Machinist
  I want adding, updating, duplicating, removing, pruning, synchronizing, and configuring presets on embedded project cutters to enforce identical sorted storage, duplicate-ID validation, V-Carve flat clearing cutter protection, rest and carryover invalidation, and Undo behavior across desktop, command-line, and automation interfaces
  So that embedded project tool libraries stay deterministic across surfaces and never silently delete active clearing cutters or leave stale machining passes

  @ignore
  Scenario: Adding a cutter to the project library inserts it in deterministic sorted order without flagging unrelated operations out of date
    Given a variable "cutter_dia" with an arbitrary value between 2.0 and 10.0
    And a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    And baseline toolpaths have been generated for the setup
    When I add a new flat-endmill cutter of diameter $cutter_dia mm to the project tool library
    Then the project tool library contains the added cutter with diameter $cutter_dia mm
    And the project tool library is ordered deterministically by cutter identifier
    And the unrelated facing operation remains up to date

  @ignore
  Scenario: Updating an embedded project cutter flags primary, V-Carve clearing, rest machining, and carryover operations out of date
    Given a variable "updated_dia" with an arbitrary value between 3.0 and 8.0
    And a prismatic-block 3D model
    And a 3-axis setup with two-sided-allowance-box stock
    And a 2d-pocket operation with a larger-flat-endmill cutter
    And the operation uses sharp-corner-pocket
    And a 2d-pocket operation with a smaller-flat-endmill cutter
    And the operation uses rest-machining-from-previous
    And a V-Carve engraving operation sharing that larger flat-endmill as its flat clearing cutter
    And a 3-axis setup with flipped-180-carryover-box stock
    And a facing operation with a flat-endmill cutter
    And baseline toolpaths have been generated for all setups
    When I update the embedded larger flat-endmill cutter diameter to $updated_dia mm
    Then the embedded larger flat-endmill cutter diameter equals $updated_dia mm
    And the roughing pocket operation is flagged out of date
    And the V-Carve engraving operation is flagged out of date
    And the downstream rest machining operation is flagged out of date
    And every operation in the downstream carryover setup is flagged out of date

  @ignore
  Scenario: Synchronizing embedded cutters from the global library overwrites matching definitions and flags primary, V-Carve clearing, and rest operations out of date
    Given a variable "global_flute_len" with an arbitrary value between 12.0 and 24.0
    And a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a larger-flat-endmill cutter
    And the operation uses sharp-corner-pocket
    And a 2d-pocket operation with a smaller-flat-endmill cutter
    And the operation uses rest-machining-from-previous
    And a V-Carve engraving operation sharing that larger flat-endmill as its flat clearing cutter
    And the global library copy of that cutter has flute length $global_flute_len mm
    And baseline toolpaths have been generated for the setup
    When I synchronize embedded project cutters from the global library with overwrite enabled
    Then the embedded larger flat-endmill cutter flute length equals $global_flute_len mm
    And the roughing pocket operation is flagged out of date
    And the V-Carve engraving operation is flagged out of date
    And the downstream rest machining operation is flagged out of date

  @ignore
  Scenario: Force-removing a cutter referenced as a V-Carve flat clearing cutter detaches its reference and flags dependent rest and carryover operations out of date
    Given a prismatic-block 3D model
    And a 3-axis setup with two-sided-allowance-box stock
    And a V-Carve engraving operation with a V-bit cutter and flat clearing cutter
    And a 3-axis setup with flipped-180-carryover-box stock
    And a facing operation with a flat-endmill cutter
    And baseline toolpaths have been generated for all setups
    When I force-remove the V-Carve flat clearing cutter from the project tool library
    Then the project tool library no longer contains the removed clearing cutter
    And the V-Carve engraving operation has no flat clearing cutter assigned
    And the V-Carve engraving operation is flagged out of date
    And every operation in the downstream carryover setup is flagged out of date

  @ignore
  Scenario: Pruning unused project cutters removes idle cutters and keeps an active V-Carve flat clearing cutter
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a V-Carve engraving operation with a V-bit cutter and flat clearing cutter
    And an unused ball-nose cutter in the project tool library
    When I prune unused cutters from the project tool library
    Then the project tool library no longer contains the unused ball-nose cutter
    And the project tool library retains the V-Carve flat clearing cutter

  @ignore
  Scenario: Updating a cutting material preset on an embedded project cutter flags referencing operations and downstream rest operations out of date
    Given a variable "preset_rpm" with an arbitrary integer between 10000 and 18000
    And a variable "preset_feed" with an arbitrary value between 400.0 and 1200.0
    And a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a larger-flat-endmill cutter
    And the operation uses sharp-corner-pocket
    And a 2d-pocket operation with a smaller-flat-endmill cutter
    And the operation uses rest-machining-from-previous
    And baseline toolpaths have been generated for the setup
    When I upsert a workpiece material preset with $preset_rpm RPM and $preset_feed mm/min feedrate on the roughing cutter
    Then the embedded roughing cutter stores the preset at $preset_rpm RPM and $preset_feed mm/min feedrate
    And the roughing pocket operation is flagged out of date
    And the downstream rest machining operation is flagged out of date

  @ignore
  Scenario Outline: Submitting an invalid <fault> project tool library request leaves the project tool library unchanged and reports a specific error
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a 2d-pocket operation with a flat-endmill cutter
    And a V-Carve engraving operation with a V-bit cutter and flat clearing cutter
    When I submit an invalid <fault> project tool library request
    Then the project tool library request is rejected with a <fault> error
    And the project tool library remains unchanged

    Examples:
      | fault                                           |
      | duplicate-cutter-id                             |
      | invalid-cutter-geometry                         |
      | referenced-primary-cutter-without-force         |
      | referenced-vcarve-clearing-cutter-without-force |
      | unknown-cutter-id                               |

  @ignore
  Scenario: Undoing force removal of a project cutter restores the cutter and its V-Carve flat clearing reference
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a V-Carve engraving operation with a V-bit cutter and flat clearing cutter
    And the V-Carve flat clearing cutter has been force-removed from the project tool library
    When I invoke Undo
    Then the project tool library retains the V-Carve flat clearing cutter
    And the V-Carve engraving operation references the restored flat clearing cutter
