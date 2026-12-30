@automation
Feature: Full Local Automation Tool Surface, Resources, Prompts, Security, and Live Desktop Control
  As a CNC Machinist
  I want local automation tools, resource catalogs, guided machining prompts, workspace security boundaries, and live desktop viewport controls to operate predictably end to end
  So that automated workflows and assistants can inspect, configure, verify, and preview machining jobs safely

  Scenario: Automation project_new creates a pure-2D project file on disk
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run automation project action project-new-pure-2d
    Then local automation confirms project action project-new-pure-2d

  Scenario: Automation project_save persists the active project cleanly
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run automation project action project-save
    Then local automation confirms project action project-save

  Scenario: Automation project_swap_machine swaps the active project machine to milo-1.5
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run automation project action project-swap-milo
    Then local automation confirms project action project-swap-milo

  Scenario: Automation CAD inspection reports positive face counts and project model entries
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I inspect the project model through local automation
    Then local automation CAD inspection reports a positive face count
    And local automation reports a non-empty project model list

  Scenario: Automation entity measurement reports positive face counts
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run automation project action measure-entities
    Then local automation confirms project action measure-entities

  Scenario: Automation reach analysis reports cutter diameter for a project tool
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run automation project action reach-analysis
    Then local automation confirms project action reach-analysis

  Scenario: Automation sample catalog lists built-in sample projects
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run automation setup or catalog action sample-catalog-list
    Then local automation confirms setup or catalog action sample-catalog-list

  Scenario: Automation setup inspection reports a WCS frame for the primary setup
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run automation setup or catalog action setup-inspect
    Then local automation confirms setup or catalog action setup-inspect

  Scenario: Automation setup_manage duplicates an existing setup
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run automation setup or catalog action setup-duplicate
    Then local automation confirms setup or catalog action setup-duplicate

  Scenario: Automation setup_manage renames an existing secondary setup
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a secondary setup exists in the project
    When I run automation setup or catalog action setup-rename-secondary
    Then local automation confirms setup or catalog action setup-rename-secondary

  Scenario: Automation setup_manage removes an existing secondary setup
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a secondary setup exists in the project
    When I run automation setup or catalog action setup-remove-secondary
    Then local automation confirms setup or catalog action setup-remove-secondary

  Scenario: Automation sketch tools create a rectangular sketch listed in sketch_list
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run automation setup or catalog action sketch-create
    Then local automation confirms setup or catalog action sketch-create

  Scenario: Automation workholding_add places a vise fixture on the setup
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run automation fixture or tool action vise-add
    Then local automation confirms fixture or tool action vise-add

  Scenario: Automation workholding_remove deletes an existing vise fixture from the setup
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a vise fixture exists on the primary setup
    When I run automation fixture or tool action vise-remove
    Then local automation confirms fixture or tool action vise-remove

  Scenario: Automation keepout_manage adds a shared keep-out region
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run automation fixture or tool action keepout-add
    Then local automation confirms fixture or tool action keepout-add

  Scenario: Automation keepout_manage removes an existing shared keep-out region
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a shared keep-out region exists in the project
    When I run automation fixture or tool action keepout-remove
    Then local automation confirms fixture or tool action keepout-remove

  Scenario: Automation catalog tools list built-in materials, machines, and post-processors
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I list shop catalogs through local automation
    Then local automation lists at least 13 materials
    And local automation lists built-in machines and post-processors

  Scenario: Automation tools_manage adds a cutter to the project tool library
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run automation fixture or tool action tool-add
    Then local automation confirms fixture or tool action tool-add

  Scenario: Automation tools_manage removes an existing spare cutter from the project tool library
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And an unused spare cutter exists in the project tool library
    When I run automation fixture or tool action tool-remove-spare
    Then local automation confirms fixture or tool action tool-remove-spare

  Scenario: Automation op_add creates a facing operation visible to op_inspect
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run automation operation or bundle action op-add-facing
    Then local automation confirms operation or bundle action op-add-facing

  Scenario: Automation op_edit updates an existing facing operation name
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I run automation operation or bundle action op-edit-facing
    Then local automation confirms operation or bundle action op-edit-facing

  Scenario: Automation op_manage removes an existing facing operation from the setup
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I run automation operation or bundle action op-remove-facing
    Then local automation confirms operation or bundle action op-remove-facing

  Scenario: Automation machinability advisor checks a setup with a facing operation
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run the machinability advisor check through local automation
    Then the machinability advisor returns a structured report
    And project validation reports zero-errors

  Scenario: Automation verify_gcode backplots a valid cutting program
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run automation operation or bundle action verify-gcode-valid
    Then local automation confirms operation or bundle action verify-gcode-valid

  Scenario: Automation bundle_manage packs a portable project archive on disk
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I run automation operation or bundle action bundle-pack
    Then local automation confirms operation or bundle action bundle-pack

  Scenario: Automation bundle_manage unpacks a portable project archive to disk
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a packed automation project bundle exists on disk
    When I run automation operation or bundle action bundle-unpack
    Then local automation confirms operation or bundle action bundle-unpack

  Scenario: Automation resource catalog URIs return structured project, catalog, setup, and operation payloads
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I read the project-and-catalog automation resource
    And I read the setup-and-operation automation resource
    Then every automation resource returns structured project, catalog, setup, and operation data

  Scenario: Automation guided machining prompt templates resolve with caller parameters
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And a facing operation with a flat-endmill cutter
    When I request the guided-machining-templates automation prompt
    Then every guided machining prompt template returns non-empty messages containing caller parameters

  Scenario: Local automation server rejects path-traversal and out-of-workspace file requests
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I request path-traversal and out-of-workspace files through the automation server
    Then out-of-workspace file paths are refused
    And the automation project manifest is unchanged

  Scenario: Standard-IO automation transport serves initialization and project inspection
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    When I send inspection queries over the standard-IO automation transport
    Then standard-IO automation transport returns matching project names and catalog counts

  @gui
  Scenario: Live desktop automation focuses browser items, selects models, and frames setup parts
    Given a desktop session with an open machining project and the embedded local automation server enabled
    When I navigate desktop selection targets through desktop automation
    Then the desktop workspace focuses the requested browser item
    And the desktop workspace selects the target model
    And the desktop workspace frames the setup part

  @gui
  Scenario: Live desktop automation opens external G-code in standalone backplot mode without mutating the project
    Given a desktop session with an open machining project and the embedded local automation server enabled
    And an external G-code file containing a valid multi-pass cutting program
    When I open the external G-code in backplot mode through desktop automation
    Then the desktop workspace opens the external G-code program in standalone backplot mode with positive removed volume
