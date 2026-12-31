@gui @workspace @machines @post
Feature: First-Class Machine Definition and Post-Processor Document Tabs
  As a CNC Machinist
  I want to open built-in and portable machine definitions and post-processors directly in workspace document tabs with copy-on-write built-in auto-forking, standard save and close prompts, preamble and postamble editing with post-switch divergence confirmation, and unambiguous preset-versus-file linking
  So that I can edit, share, and manage machine and post-processor files alongside my CAM projects without modal dialog lock-in or accidental changes to built-in presets

  @ignore
  Scenario Outline: Opening a built-in <profile_kind> preset opens a read-only document tab with a collapsible library sidebar
    Given an open desktop workspace
    When I open a built-in <profile_kind> preset into a workspace document tab
    Then the active workspace tab has the <profile_kind> document kind badge
    And the active document tab displays the read-only built-in auto-fork banner
    And the collapsible preset library sidebar is available inside the <profile_kind> tab

    Examples:
      | profile_kind       |
      | machine-definition |
      | post-processor     |

  @ignore
  Scenario Outline: First edit on a built-in <profile_kind> document tab forks an unsaved custom copy without altering the built-in preset
    Given an open desktop workspace
    And a built-in <profile_kind> preset is open in a workspace document tab
    When I edit a parameter in the active <profile_kind> document tab
    Then the active <profile_kind> document tab forks into an unsaved custom copy marked dirty
    And the original built-in <profile_kind> preset remains read-only and unmodified

    Examples:
      | profile_kind       |
      | machine-definition |
      | post-processor     |

  @ignore
  Scenario Outline: Saving a forked <profile_kind> document tab to a portable file clears the dirty marker and records the file path
    Given an open desktop workspace
    And an unsaved forked <profile_kind> document tab is active
    When I save the active <profile_kind> document tab to a portable file path
    Then the saved <profile_kind> file exists on disk with the edited parameter
    And the active <profile_kind> document tab dirty indicator is cleared

    Examples:
      | profile_kind       |
      | machine-definition |
      | post-processor     |

  @ignore
  Scenario Outline: Opening a saved portable <profile_kind> file loads it directly into a clean document tab
    Given an open desktop workspace
    And a saved portable <profile_kind> file exists on disk
    When I open the portable <profile_kind> file from the desktop workspace
    Then the active workspace tab displays the loaded portable <profile_kind> document
    And the active <profile_kind> document tab has no unsaved dirty indicator

    Examples:
      | profile_kind       |
      | machine-definition |
      | post-processor     |

  @ignore
  Scenario Outline: Closing an unsaved <profile_kind> document tab with <choice> action follows the unified dirty prompt
    Given an open desktop workspace
    And an unsaved forked <profile_kind> document tab is active
    When I request to close the active <profile_kind> document tab and choose <choice>
    Then the <profile_kind> document tab close prompt resolves according to <choice>

    Examples:
      | profile_kind       | choice  |
      | machine-definition | cancel  |
      | machine-definition | discard |
      | post-processor     | cancel  |
      | post-processor     | discard |

  @ignore
  Scenario: Undoing an edit inside a machine definition document tab reverts the modified parameter
    Given an open desktop workspace
    And a custom machine definition document tab has an uncommitted parameter edit
    When I invoke undo
    Then the active machine definition document tab reverts the parameter to its prior value

  @ignore
  Scenario: Editing preamble and postamble inside a machine definition document tab marks the tab dirty and updates the custom badge
    Given an open desktop workspace
    And a custom machine definition document tab is active
    When I edit the preamble and postamble G-code lines in the active machine definition tab
    Then the machine definition tab displays the custom-override preamble badge
    And the active machine definition document tab is marked dirty

  @ignore
  Scenario: Resetting customized preamble and postamble inside a machine definition document tab restores the inherited post-processor lines
    Given an open desktop workspace
    And a custom machine definition document tab with customized preamble and postamble lines is active
    When I click Reset to Post Default in the active machine definition tab
    Then the machine definition tab displays the inherited-from-post preamble badge
    And the preamble and postamble editor shows the default post-processor lines

  @ignore
  Scenario Outline: Switching post-processor on a machine tab with customized preamble and choosing <modal_action> resolves the divergence modal
    Given an open desktop workspace
    And a custom machine definition document tab with customized preamble and postamble lines is active
    When I switch the default post-processor in the machine tab and choose <modal_action> in the divergence modal
    Then the machine definition tab post-processor and preamble state match <modal_action>

    Examples:
      | modal_action            |
      | overwrite-with-new-post |
      | keep-custom-gcode       |
      | cancel                  |

  @ignore
  Scenario Outline: Selecting <source_mode> post-processor reference source in a machine definition tab updates the source badge and clears the opposite variant
    Given an open desktop workspace
    And a custom machine definition document tab is active
    When I link the machine tab default post-processor using the <source_mode> source selector
    Then the machine definition tab displays the <source_mode> source badge
    And the serialized machine definition emits only the <source_mode> post-processor key

    Examples:
      | source_mode    |
      | library-preset |
      | external-file  |

  @ignore
  Scenario Outline: Machine and post-processor document tabs render tab badges within 1 px drift and zero exotic glyphs in <theme> theme
    Given an open desktop workspace
    And open machine definition and post-processor document tabs beside a CAM project tab
    When I inspect the multi-kind workspace tab bar in <theme> theme
    Then the workspace tab bar displays distinct M and P document badges with height drift within 1 px
    And the workspace tab bar renders zero missing glyphs

    Examples:
      | theme |
      | light |
      | dark  |
